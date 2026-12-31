//! The tales service. It reads Tales From Eorzea from Ghost, which runs in
//! its own containers (see deploy/ghost/compose.yaml), and gives the site
//! what its Tales pages show:
//!
//! - GET /api/tales/posts?page=N: a page of cards, newest first;
//! - GET /api/tales/posts/<slug>: a tale, cleaned (src/clean.rs), with the
//!   tales before and after it;
//! - GET /api/tales/author: who writes the tales, from their Ghost profile,
//!   for the homepage's introduction;
//! - GET /tales and /tales/<slug>: the pages themselves, the site's own
//!   index.html with each page's link-preview tags written in (src/page.rs);
//! - GET /tales/images/…: the tales' pictures, from Ghost;
//! - GET /api/live: what the Live page shows, from YouTube (src/youtube.rs):
//!   the stream that's live, coming next or newest, the playlists and the
//!   Shorts;
//! - GET /health: for Docker's health check.
//!
//! Each answer from Ghost is kept for a minute, so a newly published tale
//! shows within a minute. If Ghost can't be reached, the service keeps
//! serving the last copy it had, up to a day old; with nothing to serve, it
//! says so (503), and the Tales pages say the tales can't be loaded.
//! YouTube's answers are kept in the same way: the stream that leads the
//! Live page for a minute, so the page changes within a minute of going
//! live, and the channel, its playlists and its Shorts for a quarter of an
//! hour.
//!
//! On the server it runs in its own container next to the site, and the
//! site's nginx passes it everything under /tales and /api/tales, and
//! /api/live (see compose.yaml and deploy/nginx.conf). Run `shop-tales
//! --help` for its options and settings.

// The shop's own code, shared with the site and the orders service (core/),
// so the service opens shop.toml as the orders service does, and gives the
// site exactly what it reads.
use shop_core::{api, config, live, tales, vars};

mod clean;
mod ghost;
mod page;
mod settings;
mod youtube;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use config::Config;
use ghost::{Ghost, Told};
use serde::Deserialize;
use settings::{Lookup, Settings};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path as FilePath, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tales::{Card, Cards, Neighbour};
use tokio::sync::Semaphore;
use youtube::YouTube;

/// How long an answer from Ghost is used before Ghost is asked again. The
/// stream that leads the Live page is kept as long, so the page changes
/// within a minute of a stream starting.
const FRESH: Duration = Duration::from_secs(60);
/// How long the channel, its playlists and its Shorts are used before
/// YouTube is asked again: they change far less often, and every request
/// comes out of YouTube's daily allowance.
const FRESH_SHELVES: Duration = Duration::from_secs(15 * 60);
/// How long the last answer is kept for when Ghost or YouTube can't be
/// reached.
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);
/// How long to wait after one of them couldn't be reached before asking
/// again.
const RESTING: Duration = Duration::from_secs(10);
/// Pictures read from Ghost at once, at most: each is held in memory while
/// it's passed on.
const PICTURES_AT_ONCE: usize = 8;

struct Service {
    /// None until GHOST_CONTENT_API_KEY is set.
    ghost: Option<Arc<Ghost>>,
    /// The site's own index.html, which the Tales pages are made from. None
    /// without --page.
    template: Option<String>,
    site: page::Site,
    /// Every tale's slug and title, newest first.
    every: Kept<Vec<Neighbour>>,
    /// The cards, by page.
    cards: Kept<Vec<Card>>,
    /// The tales, by slug: None for a tale Ghost doesn't have.
    told: Kept<Option<Told>>,
    /// Who writes the tales: None while Ghost has no author to give.
    author: Kept<Option<tales::Author>>,
    pictures: Semaphore,
    /// None until YOUTUBE_API_KEY and YOUTUBE_CHANNEL are both set: the
    /// Live page then gets the sample.
    youtube: Option<Arc<YouTube>>,
    /// The channel, once its handle has been looked up.
    channel: Kept<youtube::Found>,
    /// The channel's livestreams: the one that leads the Live page, and
    /// which of them aren't over.
    streams: Kept<youtube::Streams>,
    /// The channel's playlists and Shorts.
    shelves: Kept<(Vec<live::Playlist>, Vec<live::Video>)>,
}

/// Answers from Ghost or YouTube, kept for a while (see FRESH, KEPT and
/// RESTING).
struct Kept<T> {
    slots: Mutex<HashMap<String, Arc<Slot<T>>>>,
    /// How long an answer is used before asking again.
    fresh: Duration,
    /// What the answers are, for the log: "the tales".
    what: &'static str,
}

struct Slot<T> {
    /// The last answer, and when it came.
    copy: Mutex<Option<(Arc<T>, Instant)>>,
    /// When Ghost last couldn't be reached for this.
    failed: Mutex<Option<Instant>>,
    /// Held while Ghost is being asked, so it's only asked once at a time.
    asking: tokio::sync::Mutex<()>,
}

impl<T: Send + Sync + 'static> Kept<T> {
    fn new(fresh: Duration, what: &'static str) -> Kept<T> {
        Kept {
            slots: Mutex::new(HashMap::new()),
            fresh,
            what,
        }
    }

    fn slot(&self, key: &str, now: Instant) -> Arc<Slot<T>> {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if !slots.contains_key(key) {
            // Forget answers too old to use, such as tales since deleted.
            slots.retain(|_, slot| {
                Arc::strong_count(slot) > 1 || slot.copy_within(now, KEPT).is_some()
            });
        }
        slots
            .entry(key.to_string())
            .or_insert_with(|| {
                Arc::new(Slot {
                    copy: Mutex::new(None),
                    failed: Mutex::new(None),
                    asking: tokio::sync::Mutex::new(()),
                })
            })
            .clone()
    }

    /// The answer for `key`: the one kept, while it's fresh, or else a new
    /// one (`ask`). If that can't be had, the one kept, if it isn't too old.
    async fn get(
        &self,
        key: &str,
        now: Instant,
        ask: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Result<Arc<T>, String> {
        let slot = self.slot(key, now);
        if let Some(copy) = slot.copy_within(now, self.fresh) {
            return Ok(copy);
        }
        let resting = slot
            .failed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some_and(|failed| now.saturating_duration_since(failed) < RESTING);
        if resting {
            return slot
                .copy_within(now, KEPT)
                .ok_or_else(|| format!("{} could not be read a moment ago", self.what));
        }
        let _asking = match slot.asking.try_lock() {
            Ok(asking) => asking,
            // It's being asked for already: the copy kept will do meanwhile.
            Err(_) => match slot.copy_within(now, KEPT) {
                Some(copy) => return Ok(copy),
                None => slot.asking.lock().await,
            },
        };
        // The answer may have come while this waited.
        if let Some(copy) = slot.copy_within(now, self.fresh) {
            return Ok(copy);
        }
        let asked = tokio::task::spawn_blocking(ask)
            .await
            .unwrap_or_else(|e| Err(format!("reading {} stopped ({e})", self.what)));
        match asked {
            Ok(answer) => {
                let answer = Arc::new(answer);
                *slot.copy.lock().unwrap_or_else(|e| e.into_inner()) = Some((answer.clone(), now));
                *slot.failed.lock().unwrap_or_else(|e| e.into_inner()) = None;
                Ok(answer)
            }
            Err(problem) => {
                *slot.failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
                match slot.copy_within(now, KEPT) {
                    Some(copy) => {
                        println!(
                            "Could not read {} ({problem}); using the copy from before",
                            self.what
                        );
                        Ok(copy)
                    }
                    None => {
                        println!("Could not read {} ({problem})", self.what);
                        Err(problem)
                    }
                }
            }
        }
    }
}

impl<T> Slot<T> {
    /// The copy kept, if it came less than `age` before `now`.
    fn copy_within(&self, now: Instant, age: Duration) -> Option<Arc<T>> {
        self.copy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|(_, at)| now.saturating_duration_since(*at) < age)
            .map(|(copy, _)| copy.clone())
    }
}

impl Service {
    fn ghost(&self) -> Result<Arc<Ghost>, String> {
        self.ghost
            .clone()
            .ok_or_else(|| "GHOST_CONTENT_API_KEY isn't set in .env".to_string())
    }

    /// Every tale's slug and title, newest first.
    async fn every(&self, now: Instant) -> Result<Arc<Vec<Neighbour>>, String> {
        let ghost = self.ghost()?;
        self.every.get("every", now, move || ghost.index()).await
    }

    /// A page of cards.
    async fn cards(&self, page: u32, now: Instant) -> Result<Arc<Vec<Card>>, String> {
        let ghost = self.ghost()?;
        self.cards
            .get(&page.to_string(), now, move || {
                Ok(ghost.page(page)?.iter().map(ghost::Post::card).collect())
            })
            .await
    }

    /// Who writes the tales. A profile changes rarely, so it's kept as long
    /// as the Live page's playlists are.
    async fn author(&self, now: Instant) -> Result<Arc<Option<tales::Author>>, String> {
        let ghost = self.ghost()?;
        self.author.get("author", now, move || ghost.author()).await
    }

    /// A tale, and its link previews: None if Ghost doesn't have it.
    async fn told(&self, slug: &str, now: Instant) -> Result<Arc<Option<Told>>, String> {
        let ghost = self.ghost()?;
        let wanted = slug.to_string();
        self.told
            .get(slug, now, move || {
                Ok(ghost.post(&wanted)?.map(|post| post.told()))
            })
            .await
    }

    /// A tale, with the tales before and after it. None if there's no such
    /// tale.
    async fn tale(&self, slug: &str, now: Instant) -> Result<Option<Found>, String> {
        if !tales::is_slug(slug) {
            return Ok(None);
        }
        let every = self.every(now).await?;
        // Only tales Ghost has listed are asked for, so a made-up address
        // never reaches Ghost. (After 100 requests in a row that it can't
        // answer, Ghost turns the key down for at least an hour.)
        let Some(at) = every.iter().position(|listed| listed.slug == slug) else {
            return Ok(None);
        };
        let told = self.told(slug, now).await?;
        if told.is_none() {
            return Ok(None);
        }
        Ok(Some(Found {
            told,
            newer: at
                .checked_sub(1)
                .and_then(|newer| every.get(newer))
                .cloned(),
            older: every.get(at + 1).cloned(),
        }))
    }
}

/// A tale Ghost has, with the tales either side of it.
struct Found {
    told: Arc<Option<Told>>,
    newer: Option<Neighbour>,
    older: Option<Neighbour>,
}

impl Found {
    fn told(&self) -> Option<&Told> {
        self.told.as_ref().as_ref()
    }
}

/// How many pages of cards there are for this many tales: always at least
/// one, which may be empty.
fn pages_for(tales: usize) -> u32 {
    let pages = tales.div_ceil(ghost::PER_PAGE as usize).max(1);
    u32::try_from(pages).unwrap_or(u32::MAX)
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
            eprintln!("shop-tales: {problem}\n\n{}", settings::USAGE);
            std::process::exit(2);
        }
    };
    if settings.check {
        let answering = tokio::task::spawn_blocking(move || check(settings.listen))
            .await
            .unwrap_or(false);
        std::process::exit(if answering { 0 } else { 1 });
    }
    let shop = match load_shop(&settings.shop_folder) {
        Ok(shop) => shop,
        Err(problem) => {
            eprintln!("shop-tales: {problem}");
            std::process::exit(1);
        }
    };
    let template = settings.page.as_ref().map(|path| {
        read_template(path).unwrap_or_else(|problem| {
            eprintln!("shop-tales: {problem}");
            std::process::exit(1);
        })
    });
    let ghost = match &settings.key {
        Some(key) => Some(Arc::new(Ghost::new(&settings.ghost, key))),
        None => {
            println!(
                "The tales can't be read until GHOST_CONTENT_API_KEY is set in .env. Until then the Tales pages say the tales cannot be loaded."
            );
            None
        }
    };
    let youtube = match (&settings.youtube_key, &settings.youtube_channel) {
        (Some(key), Some(channel)) => Some(Arc::new(YouTube::new(youtube::API, key, channel))),
        _ => {
            println!(
                "The Live page shows sample content until YOUTUBE_API_KEY and YOUTUBE_CHANNEL are both set in .env."
            );
            None
        }
    };
    let site = page::Site {
        site: shop.public_site(),
        name: shop.shop.name.clone(),
    };
    if site.site.address.is_none() {
        println!(
            "shop.toml has no [site] address, so the Tales pages' link previews have no pictures or addresses."
        );
    }
    let service = Arc::new(Service::new(ghost, youtube, template, site));
    let listener = match tokio::net::TcpListener::bind(settings.listen).await {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("shop-tales: can't listen on {}: {e}", settings.listen);
            std::process::exit(1);
        }
    };
    println!(
        "Answering the Tales pages on {}, with the tales from Ghost at {}{}.",
        settings.listen,
        settings.ghost,
        if service.template.is_some() {
            ""
        } else {
            " (the cards, tales and pictures only: no --page)"
        }
    );
    let served = axum::serve(listener, router(service))
        .with_graceful_shutdown(stopped())
        .await;
    if let Err(e) = served {
        eprintln!("shop-tales: {e}");
        std::process::exit(1);
    }
}

impl Service {
    fn new(
        ghost: Option<Arc<Ghost>>,
        youtube: Option<Arc<YouTube>>,
        template: Option<String>,
        site: page::Site,
    ) -> Service {
        Service {
            ghost,
            template,
            site,
            every: Kept::new(FRESH, "the tales"),
            cards: Kept::new(FRESH, "the tales"),
            told: Kept::new(FRESH, "the tales"),
            author: Kept::new(FRESH_SHELVES, "the tales' author"),
            pictures: Semaphore::new(PICTURES_AT_ONCE),
            youtube,
            channel: Kept::new(FRESH_SHELVES, "the YouTube channel"),
            streams: Kept::new(FRESH, "the livestreams"),
            shelves: Kept::new(FRESH_SHELVES, "the playlists and Shorts"),
        }
    }

    /// Everything the Live page shows. `seconds` is the time, in seconds
    /// since 1970. Without a key and a channel, the sample.
    async fn live(&self, now: Instant, seconds: i64) -> Result<live::Live, String> {
        let Some(youtube) = self.youtube.clone() else {
            return Ok(youtube::sample(seconds));
        };
        let asked = youtube.clone();
        let found = self
            .channel
            .get("channel", now, move || asked.channel())
            .await?;
        let (asked, uploads) = (youtube.clone(), found.uploads.clone());
        let streams = self
            .streams
            .get("streams", now, move || asked.streams(&uploads, seconds))
            .await?;
        let (asked, channel) = (youtube, found.channel.id.clone());
        let shelves = self
            .shelves
            .get("shelves", now, move || {
                Ok((asked.playlists(&channel)?, asked.shorts(&channel)?))
            })
            .await?;
        Ok(live::Live {
            channel: found.channel.clone(),
            sample: false,
            feature: streams.leads.clone(),
            // The playlists are kept for longer than the streams, so a
            // stream is taken out, or put back, here each time.
            playlists: youtube::over_only(&shelves.0, &streams.not_over),
            shorts: shelves.1.clone(),
        })
    }
}

/// Reads shop.toml from the shop folder, the one way every program opens it
/// (shop-core's `Config::open`). The service only needs the shop's name and
/// the site's address from it, and reads nothing else in the folder.
fn load_shop(folder: &FilePath) -> Result<Config, String> {
    let path = folder.join("shop.toml");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("can't read {}: {e}", path.display()))?;
    let lookup = Lookup::new();
    Config::open(&text, |name| lookup.get(name))
        .map_err(|problem| format!("{} needs fixing:\n{problem}", path.display()))
}

/// Reads the site's index.html, and checks the Tales pages' tags can be
/// written into it.
fn read_template(path: &PathBuf) -> Result<String, String> {
    let template =
        std::fs::read_to_string(path).map_err(|e| format!("can't read {}: {e}", path.display()))?;
    let site = page::Site {
        site: api::Site {
            address: None,
            copyright: String::new(),
            since: 0,
        },
        name: String::new(),
    };
    if !page::list(&template, &site).contains(&format!("<title>{}", tales::NAME)) {
        return Err(format!(
            "{} has no <title> in its <head> to write each page's own into",
            path.display()
        ));
    }
    Ok(template)
}

/// Whether the service is answering at `listen`, for Docker's health check.
fn check(listen: SocketAddr) -> bool {
    let ip = match listen.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(3)))
        .build()
        .into();
    agent
        .get(format!(
            "http://{}/health",
            SocketAddr::new(ip, listen.port())
        ))
        .call()
        .is_ok()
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

/// Everything the service answers.
fn router(service: Arc<Service>) -> Router {
    Router::new()
        .route(tales::API_ADDRESS, get(cards))
        .route(&format!("{}/{{slug}}", tales::API_ADDRESS), get(tale))
        .route(tales::AUTHOR_ADDRESS, get(author))
        .route(tales::ADDRESS, get(list_page))
        .route(&format!("{}/", tales::ADDRESS), get(to_list))
        .route(&format!("{}/{{slug}}", tales::ADDRESS), get(tale_page))
        .route(&format!("{}/{{slug}}/", tales::ADDRESS), get(to_tale))
        .route(&format!("{}{{*path}}", clean::PICTURES), get(picture))
        .route(live::API_ADDRESS, get(live_now))
        .route("/health", get(|| async { "ok\n" }))
        .with_state(service)
}

/// An answer for the site's code: JSON, never kept by browsers or indexed.
fn json(status: StatusCode, body: String) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-cache"),
            (header::HeaderName::from_static("x-robots-tag"), "noindex"),
        ],
        body,
    )
        .into_response()
}

fn problem(status: StatusCode, words: &str) -> Response {
    json(status, serde_json::json!({ "problem": words }).to_string())
}

fn unavailable() -> Response {
    let mut response = problem(
        StatusCode::SERVICE_UNAVAILABLE,
        "The tales cannot be loaded right now. Please try again later.",
    );
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    response
}

/// What the Live page shows.
async fn live_now(State(service): State<Arc<Service>>) -> Response {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_secs()).ok())
        .unwrap_or_default();
    match service.live(Instant::now(), seconds).await {
        Ok(live) => json(
            StatusCode::OK,
            serde_json::to_string(&live).unwrap_or_default(),
        ),
        Err(_) => {
            let mut response = problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "The livestreams cannot be loaded right now. Please try again later.",
            );
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            response
        }
    }
}

#[derive(Deserialize)]
struct PageQuery {
    page: Option<String>,
}

async fn cards(State(service): State<Arc<Service>>, Query(query): Query<PageQuery>) -> Response {
    let now = Instant::now();
    let page = match query.page.as_deref().map(str::parse::<u32>) {
        None => 1,
        Some(Ok(page)) if page >= 1 => page,
        Some(_) => return problem(StatusCode::NOT_FOUND, "There is no such page of tales."),
    };
    let Ok(every) = service.every(now).await else {
        return unavailable();
    };
    let pages = pages_for(every.len());
    if page > pages {
        return problem(StatusCode::NOT_FOUND, "There is no such page of tales.");
    }
    let tales = if every.is_empty() {
        Vec::new()
    } else {
        match service.cards(page, now).await {
            Ok(cards) => cards.to_vec(),
            Err(_) => return unavailable(),
        }
    };
    let cards = Cards { tales, page, pages };
    json(
        StatusCode::OK,
        serde_json::to_string(&cards).unwrap_or_default(),
    )
}

async fn tale(State(service): State<Arc<Service>>, Path(slug): Path<String>) -> Response {
    match service.tale(&slug, Instant::now()).await {
        Ok(Some(found)) => {
            let Some(told) = found.told() else {
                return problem(StatusCode::NOT_FOUND, "This tale could not be found.");
            };
            let mut tale = told.tale.clone();
            tale.newer = found.newer.clone();
            tale.older = found.older.clone();
            json(
                StatusCode::OK,
                serde_json::to_string(&tale).unwrap_or_default(),
            )
        }
        Ok(None) => problem(StatusCode::NOT_FOUND, "This tale could not be found."),
        Err(_) => unavailable(),
    }
}

/// Who writes the tales, for the homepage's introduction.
async fn author(State(service): State<Arc<Service>>) -> Response {
    match service.author(Instant::now()).await {
        Ok(author) => match author.as_ref() {
            Some(author) => json(
                StatusCode::OK,
                serde_json::to_string(author).unwrap_or_default(),
            ),
            None => problem(StatusCode::NOT_FOUND, "The tales have no author yet."),
        },
        Err(_) => unavailable(),
    }
}

/// A Tales page: HTML, checked for changes on every visit, like index.html.
fn html(status: StatusCode, body: String) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response()
}

fn no_page() -> Response {
    (StatusCode::NOT_FOUND, "Not found\n").into_response()
}

async fn list_page(State(service): State<Arc<Service>>) -> Response {
    match &service.template {
        Some(template) => html(StatusCode::OK, page::list(template, &service.site)),
        None => no_page(),
    }
}

async fn tale_page(State(service): State<Arc<Service>>, Path(slug): Path<String>) -> Response {
    let Some(template) = &service.template else {
        return no_page();
    };
    match service.tale(&slug, Instant::now()).await {
        Ok(Some(found)) => match found.told() {
            Some(told) => html(
                StatusCode::OK,
                page::tale(
                    template,
                    &service.site,
                    &slug,
                    &told.tale.card.title,
                    &told.sharing,
                ),
            ),
            None => html(StatusCode::NOT_FOUND, template.clone()),
        },
        // The site says so itself, as it does on the server's other pages.
        Ok(None) => html(StatusCode::NOT_FOUND, template.clone()),
        // The page still opens, and says the tale can't be loaded right
        // now; search engines come back later.
        Err(_) => {
            let mut response = html(StatusCode::SERVICE_UNAVAILABLE, template.clone());
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            response
        }
    }
}

/// With a / on the end, the page's own links would point inside it.
async fn to_list() -> Response {
    (
        StatusCode::MOVED_PERMANENTLY,
        [(header::LOCATION, tales::ADDRESS)],
    )
        .into_response()
}

async fn to_tale(Path(slug): Path<String>) -> Response {
    if !tales::is_slug(&slug) {
        return no_page();
    }
    (
        StatusCode::MOVED_PERMANENTLY,
        [(header::LOCATION, tales::address(&slug))],
    )
        .into_response()
}

async fn picture(State(service): State<Arc<Service>>, Path(path): Path<String>) -> Response {
    if !clean::is_picture_path(&path) {
        return no_page();
    }
    let Ok(ghost) = service.ghost() else {
        return (StatusCode::SERVICE_UNAVAILABLE, "Not available\n").into_response();
    };
    let Ok(_turn) = service.pictures.acquire().await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "Not available\n").into_response();
    };
    let asked = tokio::task::spawn_blocking(move || ghost.picture(&path))
        .await
        .unwrap_or_else(|e| Err(format!("reading Ghost stopped ({e})")));
    match asked {
        Ok(Some((kind, bytes))) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, kind),
                // A picture's address never changes what's at it.
                (
                    header::CACHE_CONTROL,
                    "public, max-age=31536000, immutable".to_string(),
                ),
                // Opened by itself, a picture (such as an SVG) can't run
                // anything.
                (
                    header::CONTENT_SECURITY_POLICY,
                    "default-src 'none'; style-src 'unsafe-inline'; sandbox".to_string(),
                ),
            ],
            bytes,
        )
            .into_response(),
        Ok(None) => no_page(),
        Err(problem) => {
            println!("Could not read a picture from Ghost: {problem}");
            (StatusCode::BAD_GATEWAY, "The picture could not be loaded\n").into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use tower::ServiceExt;

    /// A stand-in for Ghost: its Content API and its pictures, with three
    /// tales, newest first. It notes what it was asked, and can stop
    /// answering, like Ghost when it's down.
    #[derive(Default)]
    struct StandIn {
        asked: Mutex<Vec<String>>,
        down: AtomicBool,
        /// Where to send every request to the API instead, if anywhere.
        redirect: Mutex<Option<String>>,
        /// How many times the API was asked.
        times: AtomicUsize,
    }

    const TALES: [(&str, &str, &str); 3] = [
        ("day-three", "Day Three", "2026-12-03T10:00:00.000+00:00"),
        ("day-two", "Day Two", "2026-12-02T10:00:00.000+00:00"),
        (
            "day-one",
            "Day One of Early Access",
            "2026-12-01T10:00:00.000+00:00",
        ),
    ];

    const KEY: &str = "0123456789abcdef0123456789";

    async fn stand_in_ghost(state: Arc<StandIn>) -> String {
        async fn posts(
            State(state): State<Arc<StandIn>>,
            Query(query): Query<HashMap<String, String>>,
            headers: axum::http::HeaderMap,
            uri: axum::http::Uri,
        ) -> Response {
            state.times.fetch_add(1, Ordering::SeqCst);
            state.asked.lock().unwrap().push(uri.to_string());
            if state.down.load(Ordering::SeqCst) {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
            if let Some(elsewhere) = state.redirect.lock().unwrap().clone() {
                return (
                    StatusCode::MOVED_PERMANENTLY,
                    [(header::LOCATION, format!("{elsewhere}{uri}"))],
                )
                    .into_response();
            }
            // Ghost redirects anything that didn't come over HTTPS, key and
            // all.
            if headers.get("x-forwarded-proto").map(|v| v.as_bytes()) != Some(b"https") {
                return (
                    StatusCode::MOVED_PERMANENTLY,
                    [(
                        header::LOCATION,
                        format!("https://cms.aetherandallure.com{uri}"),
                    )],
                )
                    .into_response();
            }
            if query.get("key").map(String::as_str) != Some(KEY) {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            let path = uri.path();
            let posts: Vec<String> = if let Some(slug) = path
                .strip_prefix("/ghost/api/content/posts/slug/")
                .and_then(|rest| rest.strip_suffix('/'))
            {
                match TALES.iter().find(|(s, _, _)| *s == slug) {
                    Some((slug, title, date)) => vec![ghost::tests::post_json(slug, title, date)],
                    None => {
                        return (
                            StatusCode::NOT_FOUND,
                            r#"{"errors":[{"message":"Resource not found error, cannot read post.","type":"NotFoundError"}]}"#,
                        )
                            .into_response();
                    }
                }
            } else if query.get("fields").map(String::as_str) == Some("slug,title") {
                TALES
                    .iter()
                    .map(|(slug, title, _)| format!(r#"{{"slug":"{slug}","title":"{title}"}}"#))
                    .collect()
            } else {
                let limit: usize = query["limit"].parse().unwrap();
                let page: usize = query["page"].parse().unwrap();
                TALES
                    .iter()
                    .skip((page - 1) * limit)
                    .take(limit)
                    .map(|(slug, title, date)| ghost::tests::post_json(slug, title, date))
                    .collect()
            };
            let body = format!(
                r#"{{"posts":[{}],"meta":{{"pagination":{{"page":1,"limit":15,"pages":1,"total":{},"next":null,"prev":null}}}}}}"#,
                posts.join(","),
                posts.len()
            );
            ([(header::CONTENT_TYPE, "application/json")], body).into_response()
        }

        async fn authors(
            State(state): State<Arc<StandIn>>,
            Query(query): Query<HashMap<String, String>>,
            uri: axum::http::Uri,
        ) -> Response {
            state.asked.lock().unwrap().push(uri.to_string());
            if query.get("key").map(String::as_str) != Some(KEY) {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            (
                [(header::CONTENT_TYPE, "application/json")],
                r#"{"authors":[{"id":"1","name":" Sigrid Halvorsen ","slug":"sigrid","profile_image":"https://cms.aetherandallure.com/content/images/2026/12/sigrid.webp","bio":"A Master Artisan of Sagittarius.","url":"https://cms.aetherandallure.com/author/sigrid/","count":{"posts":3}}]}"#,
            )
                .into_response()
        }

        async fn pictures(State(state): State<Arc<StandIn>>, uri: axum::http::Uri) -> Response {
            state.asked.lock().unwrap().push(uri.to_string());
            match uri.path() {
                "/content/images/2026/12/snow.jpg" => {
                    ([(header::CONTENT_TYPE, "image/jpeg")], "JPEG").into_response()
                }
                // A size Ghost can't make: it sends it to the picture itself.
                "/content/images/size/w600/2026/12/map.svg" => (
                    StatusCode::FOUND,
                    [(header::LOCATION, "/content/images/2026/12/map.svg")],
                )
                    .into_response(),
                "/content/images/2026/12/map.svg" => {
                    ([(header::CONTENT_TYPE, "image/svg+xml")], "<svg/>").into_response()
                }
                "/content/images/2026/12/page.html" => {
                    ([(header::CONTENT_TYPE, "text/html")], "<p>").into_response()
                }
                // Anything Ghost isn't serving goes to its private-site page.
                _ => (
                    StatusCode::FOUND,
                    [(
                        header::LOCATION,
                        "/private/?r=%2Fcontent%2Fimages%2Fgone.jpg",
                    )],
                )
                    .into_response(),
            }
        }

        let app = Router::new()
            .route("/ghost/api/content/posts/", get(posts))
            .route("/ghost/api/content/authors/", get(authors))
            .route("/ghost/api/content/posts/slug/{slug}/", get(posts))
            .route("/content/images/{*path}", get(pictures))
            .with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{address}")
    }

    fn site() -> page::Site {
        page::Site {
            site: api::Site {
                address: Some("https://aetherandallure.com".into()),
                copyright: "Jason Telford".into(),
                since: 2026,
            },
            name: "Aether & Allure".into(),
        }
    }

    /// The service, reading the stand-in for Ghost.
    async fn service() -> (Arc<Service>, Arc<StandIn>) {
        let state = Arc::new(StandIn::default());
        let address = stand_in_ghost(state.clone()).await;
        let service = Service::new(
            Some(Arc::new(Ghost::new(&address, KEY))),
            None,
            Some(include_str!("../../index.html").to_string()),
            site(),
        );
        (Arc::new(service), state)
    }

    async fn ask(
        service: &Arc<Service>,
        address: &str,
    ) -> (StatusCode, axum::http::HeaderMap, String) {
        let request = Request::get(address).body(Body::empty()).unwrap();
        let response = router(service.clone()).oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    #[tokio::test]
    async fn the_cards_come_newest_first() {
        let (service, ghost) = service().await;
        let (status, headers, body) = ask(&service, "/api/tales/posts").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(headers["x-robots-tag"], "noindex");
        assert_eq!(headers["cache-control"], "no-cache");
        let cards: Cards = serde_json::from_str(&body).unwrap();
        assert_eq!((cards.page, cards.pages), (1, 1));
        let slugs: Vec<&str> = cards.tales.iter().map(|card| card.slug.as_str()).collect();
        assert_eq!(slugs, ["day-three", "day-two", "day-one"]);
        assert_eq!(cards.tales[2].date, "1 December 2026");
        // Ghost was asked over "HTTPS", with the key, 12 to a page.
        let asked = ghost.asked.lock().unwrap().clone();
        assert!(
            asked
                .iter()
                .any(|a| a.contains("limit=12") && a.contains("include=tags%2Cauthors")),
            "{asked:?}"
        );
        // There's no second page.
        assert_eq!(
            ask(&service, "/api/tales/posts?page=2").await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            ask(&service, "/api/tales/posts?page=0").await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            ask(&service, "/api/tales/posts?page=x").await.0,
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn a_tale_comes_with_the_tales_either_side() {
        let (service, _) = service().await;
        let (status, _, body) = ask(&service, "/api/tales/posts/day-two").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let tale: tales::Tale = serde_json::from_str(&body).unwrap();
        assert_eq!(tale.card.title, "Day Two");
        assert_eq!(tale.newer.unwrap().slug, "day-three");
        assert_eq!(tale.older.unwrap().slug, "day-one");
        assert!(
            tale.html.contains("/tales/images/2026/12/gate.jpg"),
            "{}",
            tale.html
        );
        let (_, _, body) = ask(&service, "/api/tales/posts/day-three").await;
        let tale: tales::Tale = serde_json::from_str(&body).unwrap();
        assert_eq!(tale.newer, None);
        assert_eq!(tale.older.unwrap().title, "Day Two");
    }

    #[tokio::test]
    async fn a_made_up_tale_never_reaches_ghost() {
        let (service, ghost) = service().await;
        let (status, _, body) = ask(&service, "/api/tales/posts/day-four").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("This tale could not be found."));
        assert_eq!(
            ask(&service, "/api/tales/posts/Day-One").await.0,
            StatusCode::NOT_FOUND
        );
        let asked = ghost.asked.lock().unwrap().clone();
        assert!(!asked.iter().any(|a| a.contains("/slug/")), "{asked:?}");
    }

    #[tokio::test]
    async fn the_pages_carry_their_own_previews() {
        let (service, _) = service().await;
        let (status, headers, page) = ask(&service, "/tales").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-type"], "text/html; charset=utf-8");
        assert!(page.contains("<title>Tales From Eorzea – Aether &amp; Allure</title>"));
        let (status, _, page) = ask(&service, "/tales/day-one").await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            page.contains("<title>Day One of Early Access – Tales From Eorzea</title>"),
            "{page}"
        );
        assert!(page.contains(
            r#"<meta property="og:image" content="https://aetherandallure.com/tales/images/2026/12/snow.jpg">"#
        ));
        assert!(page.contains(r#""headline":"Day One of Early Access""#));
        // An unknown tale opens the site, which says so.
        let (status, _, page) = ask(&service, "/tales/day-four").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(page.contains("<title>Aether &amp; Allure</title>"));
        // With a / on the end, it's sent to the page without one.
        let (status, headers, _) = ask(&service, "/tales/day-one/").await;
        assert_eq!(status, StatusCode::MOVED_PERMANENTLY);
        assert_eq!(headers["location"], "/tales/day-one");
        let (status, headers, _) = ask(&service, "/tales/").await;
        assert_eq!(status, StatusCode::MOVED_PERMANENTLY);
        assert_eq!(headers["location"], "/tales");
    }

    #[tokio::test]
    async fn pictures_come_from_ghost() {
        let (service, ghost) = service().await;
        let (status, headers, body) = ask(&service, "/tales/images/2026/12/snow.jpg").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "JPEG");
        assert_eq!(headers["content-type"], "image/jpeg");
        assert_eq!(
            headers["cache-control"],
            "public, max-age=31536000, immutable"
        );
        assert!(
            headers["content-security-policy"]
                .to_str()
                .unwrap()
                .contains("sandbox")
        );
        // A size Ghost can't make is the picture itself.
        let (status, headers, _) = ask(&service, "/tales/images/size/w600/2026/12/map.svg").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-type"], "image/svg+xml");
        // Missing, not a picture, or not safe to ask for.
        assert_eq!(
            ask(&service, "/tales/images/2026/12/gone.jpg").await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            ask(&service, "/tales/images/2026/12/page.html").await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            ask(
                &service,
                "/tales/images/2026/%2e%2e/%2e%2e/ghost/api/admin/x.jpg"
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
        let asked = ghost.asked.lock().unwrap().clone();
        assert!(
            !asked.iter().any(|a| a.contains("ghost/api/admin")),
            "{asked:?}"
        );
    }

    #[tokio::test]
    async fn answers_are_kept_for_a_minute_then_asked_again() {
        let (service, ghost) = service().await;
        let start = Instant::now();
        service.every(start).await.unwrap();
        service
            .every(start + Duration::from_secs(59))
            .await
            .unwrap();
        assert_eq!(ghost.times.load(Ordering::SeqCst), 1);
        service
            .every(start + Duration::from_secs(61))
            .await
            .unwrap();
        assert_eq!(ghost.times.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn while_ghost_is_down_the_last_copy_is_used_for_a_day() {
        let (service, ghost) = service().await;
        let start = Instant::now();
        assert!(service.told("day-one", start).await.unwrap().is_some());
        ghost.down.store(true, Ordering::SeqCst);
        let later = start + Duration::from_secs(3 * 60 * 60);
        assert!(service.told("day-one", later).await.unwrap().is_some());
        // It rests a moment before asking again.
        let asked = ghost.times.load(Ordering::SeqCst);
        service
            .told("day-one", later + Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(ghost.times.load(Ordering::SeqCst), asked);
        // A day on, it's too old to use.
        let too_late = start + KEPT + Duration::from_secs(1);
        assert!(service.told("day-one", too_late).await.is_err());
        // And it's asked for again when Ghost is back.
        ghost.down.store(false, Ordering::SeqCst);
        let back = too_late + RESTING;
        assert!(service.told("day-one", back).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn with_nothing_to_show_the_pages_still_open() {
        let (service, ghost) = service().await;
        ghost.down.store(true, Ordering::SeqCst);
        let (status, headers, body) = ask(&service, "/api/tales/posts").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(headers["retry-after"], "60");
        assert!(body.contains("The tales cannot be loaded right now."));
        assert_eq!(
            ask(&service, "/api/tales/posts/day-one").await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        let (status, _, page) = ask(&service, "/tales/day-one").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(page.contains("<title>Aether &amp; Allure</title>"));
        // The Tales page needs nothing from Ghost.
        assert_eq!(ask(&service, "/tales").await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn without_the_key_the_tales_cannot_be_loaded() {
        let service = Arc::new(Service::new(
            None,
            None,
            Some(include_str!("../../index.html").to_string()),
            site(),
        ));
        assert_eq!(
            ask(&service, "/api/tales/posts").await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(ask(&service, "/tales").await.0, StatusCode::OK);
        assert_eq!(ask(&service, "/health").await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn the_key_is_never_sent_anywhere_else() {
        // Somewhere the key must never go.
        let reached = Arc::new(AtomicUsize::new(0));
        let elsewhere = {
            let reached = reached.clone();
            let app = Router::new().fallback(move || {
                let reached = reached.clone();
                async move {
                    reached.fetch_add(1, Ordering::SeqCst);
                    "{}"
                }
            });
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            tokio::spawn(async move {
                axum::serve(listener, app).await.unwrap();
            });
            format!("http://{address}")
        };
        let state = Arc::new(StandIn::default());
        *state.redirect.lock().unwrap() = Some(elsewhere);
        let address = stand_in_ghost(state.clone()).await;
        let ghost = Ghost::new(&address, KEY);
        let problem = tokio::task::spawn_blocking(move || ghost.index())
            .await
            .unwrap()
            .unwrap_err();
        assert!(problem.contains("GHOST_URL"), "{problem}");
        assert_eq!(reached.load(Ordering::SeqCst), 0);
        // A key Ghost turns down says so.
        *state.redirect.lock().unwrap() = None;
        let wrong = Ghost::new(&address, "wrong");
        let problem = tokio::task::spawn_blocking(move || wrong.index())
            .await
            .unwrap()
            .unwrap_err();
        assert!(problem.contains("GHOST_CONTENT_API_KEY"), "{problem}");
    }

    #[test]
    fn pages_hold_twelve_cards() {
        assert_eq!(pages_for(0), 1);
        assert_eq!(pages_for(12), 1);
        assert_eq!(pages_for(13), 2);
    }

    #[test]
    fn the_shop_gives_its_name_and_address() {
        // The sample shop in the repository (core/tests/sample-shop).
        let folder = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/tests/sample-shop"
        ));
        let shop = load_shop(&folder).unwrap();
        assert_eq!(shop.shop.name, "The Sample Shop");
        let site = page::Site {
            site: shop.public_site(),
            name: shop.shop.name.clone(),
        };
        assert_eq!(
            site.site.url(tales::ADDRESS).as_deref(),
            Some("https://shop.example/tales")
        );
        // Without the folder there's nothing to go on.
        let problem = load_shop(&folder.join("stock")).unwrap_err();
        assert!(problem.contains("can't read"), "{problem}");
    }

    #[test]
    fn the_pictures_are_under_the_tales_pages() {
        // nginx and `trunk serve` pass everything under /tales/ to this
        // service, so the pictures have to stay there, and a picture's
        // address is never taken for a tale's.
        assert_eq!(clean::PICTURES, "/tales/images/");
        assert!(clean::PICTURES.starts_with(&format!("{}/", tales::ADDRESS)));
        assert_eq!(tales::slug_at("/tales/images/2026/12/a.jpg"), None);
    }

    /// What the stand-in for YouTube was asked, and how it answers.
    #[derive(Default)]
    struct StandInYouTube {
        asked: Mutex<Vec<String>>,
        /// Answer everything with this status, as when the key is refused.
        refuse: Mutex<Option<u16>>,
        /// The newest upload is on air.
        on_air: Mutex<bool>,
    }

    const YOUTUBE_KEY: &str = "a-youtube-key";
    const CHANNEL: &str = "UCstandinchannel";

    /// A stand-in for YouTube's Data API, for one channel, @standin.
    async fn stand_in_youtube(state: Arc<StandInYouTube>) -> String {
        async fn list(
            State(state): State<Arc<StandInYouTube>>,
            Path(list): Path<String>,
            Query(query): Query<HashMap<String, String>>,
            headers: axum::http::HeaderMap,
            uri: axum::http::Uri,
        ) -> Response {
            state.asked.lock().unwrap().push(uri.to_string());
            if let Some(status) = *state.refuse.lock().unwrap() {
                return (
                    StatusCode::from_u16(status).unwrap(),
                    r#"{"error":{"code":403,"errors":[{"reason":"quotaExceeded"}]}}"#,
                )
                    .into_response();
            }
            // The key comes in a header, never in the address.
            if headers.get("x-goog-api-key").map(|v| v.as_bytes()) != Some(YOUTUBE_KEY.as_bytes())
                || uri.to_string().contains(YOUTUBE_KEY)
            {
                return StatusCode::FORBIDDEN.into_response();
            }
            let on_air = *state.on_air.lock().unwrap();
            // An entry in a playlist, uploaded by `owner`.
            let entry_by = |id: &str, owner: &str| {
                format!(
                    r#"{{"snippet":{{"title":"Video {id}","description":"About {id}.","videoOwnerChannelId":"{owner}","resourceId":{{"videoId":"{id}"}},"thumbnails":{{"high":{{"url":"https://i.ytimg.com/vi/{id}/hqdefault.jpg"}}}}}}}}"#
                )
            };
            let entry = |id: &str| entry_by(id, CHANNEL);
            // Made private since: no owner and no picture.
            let hidden =
                r#"{"snippet":{"title":"Private video","resourceId":{"videoId":"hidden"}}}"#;
            let items: Vec<String> = match (list.as_str(), query.get("playlistId")) {
                ("channels", _)
                    if query.get("forHandle").map(String::as_str) == Some("@standin") =>
                {
                    vec![format!(
                        r#"{{"id":"{CHANNEL}","snippet":{{"title":"Stand-in TV"}},"contentDetails":{{"relatedPlaylists":{{"uploads":"UUstandinchannel"}}}}}}"#
                    )]
                }
                ("channels", _) => Vec::new(),
                ("playlistItems", Some(playlist)) if playlist == "UUstandinchannel" => {
                    vec![entry("newest"), entry("upload"), entry("ended")]
                }
                ("playlistItems", Some(playlist)) if playlist == "UUSHstandinchannel" => {
                    vec![entry("short1"), hidden.to_string(), entry("short2")]
                }
                // The channel's own videos, on two pages for PLone.
                ("playlistItems", Some(playlist)) if playlist == "PLone" => {
                    if query.get("pageToken").map(String::as_str) == Some("more") {
                        vec![entry("one3")]
                    } else {
                        let body = format!(
                            r#"{{"items":[{},{}],"nextPageToken":"more"}}"#,
                            entry("one1"),
                            entry("one2")
                        );
                        return ([(header::CONTENT_TYPE, "application/json")], body)
                            .into_response();
                    }
                }
                ("playlistItems", Some(playlist)) if playlist == "PLtwo" => {
                    vec![entry("two1"), hidden.to_string()]
                }
                // With two of the channel's streams in it: the one that's
                // still to come, or on air, and the one that has ended.
                ("playlistItems", Some(playlist)) if playlist == "PLthree" => {
                    vec![entry("three1"), entry("newest"), entry("ended")]
                }
                // Someone else's videos, and a mix of theirs and the
                // channel's own.
                ("playlistItems", Some(playlist)) if playlist == "PLmusic" => {
                    vec![
                        entry_by("song1", "UCsomeoneelse"),
                        entry_by("song2", "UCanother"),
                    ]
                }
                ("playlistItems", Some(playlist)) if playlist == "PLmixed" => {
                    vec![entry("mine"), entry_by("theirs", "UCsomeoneelse")]
                }
                // Only videos nobody can play.
                ("playlistItems", Some(playlist)) if playlist == "PLgone" => {
                    vec![hidden.to_string()]
                }
                ("playlistItems", _) => {
                    return (
                        StatusCode::NOT_FOUND,
                        r#"{"error":{"code":404,"errors":[{"reason":"playlistNotFound"}]}}"#,
                    )
                        .into_response();
                }
                // In YouTube's own order, not the order asked for.
                ("videos", _) => {
                    assert_eq!(query["id"], "newest,upload,ended");
                    vec![
                        youtube::tests::video_json(
                            "ended",
                            "none",
                            r#""actualStartTime":"2026-12-05T19:01:00Z","actualEndTime":"2026-12-05T21:00:00Z""#,
                        ),
                        youtube::tests::video_json("upload", "none", ""),
                        if on_air {
                            youtube::tests::video_json(
                                "newest",
                                "live",
                                r#""scheduledStartTime":"2026-12-13T19:00:00Z","actualStartTime":"2026-12-13T19:00:30Z""#,
                            )
                        } else {
                            youtube::tests::video_json(
                                "newest",
                                "upcoming",
                                r#""scheduledStartTime":"2026-12-13T19:00:00Z""#,
                            )
                        },
                    ]
                }
                ("playlists", _) => {
                    assert_eq!(query["channelId"], CHANNEL);
                    let playlist = |id: &str, count: u32| {
                        format!(
                            r#"{{"id":"{id}","snippet":{{"title":"Playlist {id}","thumbnails":{{"medium":{{"url":"https://i.ytimg.com/vi/{id}/mqdefault.jpg"}}}}}},"contentDetails":{{"itemCount":{count}}}}}"#
                        )
                    };
                    // Two pages, an empty playlist that isn't shown, and
                    // three that aren't all the channel's own videos.
                    if query.get("pageToken").map(String::as_str) == Some("second") {
                        vec![playlist("PLthree", 3), playlist("PLgone", 1)]
                    } else {
                        let body = format!(
                            r#"{{"items":[{},{},{},{},{}],"nextPageToken":"second"}}"#,
                            playlist("PLone", 12),
                            playlist("PLempty", 0),
                            playlist("PLmusic", 72),
                            playlist("PLtwo", 2),
                            playlist("PLmixed", 2)
                        );
                        return ([(header::CONTENT_TYPE, "application/json")], body)
                            .into_response();
                    }
                }
                _ => return StatusCode::NOT_FOUND.into_response(),
            };
            let body = format!(r#"{{"items":[{}]}}"#, items.join(","));
            ([(header::CONTENT_TYPE, "application/json")], body).into_response()
        }

        let app = Router::new()
            .route("/youtube/v3/{list}", get(list))
            .with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{address}/youtube/v3")
    }

    /// The service, reading the stand-in for YouTube's channel `handle`.
    async fn live_service(handle: &str) -> (Service, Arc<StandInYouTube>) {
        let state = Arc::new(StandInYouTube::default());
        let address = stand_in_youtube(state.clone()).await;
        let service = Service::new(
            None,
            Some(Arc::new(YouTube::new(&address, YOUTUBE_KEY, handle))),
            None,
            site(),
        );
        (service, state)
    }

    #[tokio::test]
    async fn the_live_page_gets_the_sample_until_youtube_is_set_up() {
        let service = Arc::new(Service::new(None, None, None, site()));
        let (status, headers, body) = ask(&service, "/api/live").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(headers["x-robots-tag"], "noindex");
        assert_eq!(headers["cache-control"], "no-cache");
        let sample: live::Live = serde_json::from_str(&body).unwrap();
        assert!(sample.sample);
        assert_eq!(sample.feature.unwrap().state, live::State::Upcoming);
        assert!(!sample.playlists.is_empty() && !sample.shorts.is_empty());
    }

    #[tokio::test]
    async fn the_live_page_gets_the_channel_from_youtube() {
        let (service, youtube) = live_service("@standin").await;
        let start = Instant::now();
        let noon = youtube::tests::NOON;
        let live = service.live(start, noon).await.unwrap();
        assert!(!live.sample);
        assert_eq!(
            live.channel,
            live::Channel {
                id: CHANNEL.into(),
                name: "Stand-in TV".into(),
                handle: "@standin".into(),
            }
        );
        // The next stream leads, though YouTube listed it last.
        let feature = live.feature.unwrap();
        assert_eq!(feature.video.id, "newest");
        assert_eq!(feature.state, live::State::Upcoming);
        assert_eq!(feature.starts.as_deref(), Some("2026-12-13T19:00:00Z"));
        // Every playlist of the channel's own videos, from both pages. The
        // playlists of other people's videos, the mixed one and the one
        // with nothing to play are left out.
        let playlists: Vec<(&str, u32)> = live
            .playlists
            .iter()
            .map(|playlist| (playlist.id.as_str(), playlist.videos))
            .collect();
        // Each says how many of its videos can be played, not YouTube's
        // own count: PLtwo's private video isn't one of them.
        assert_eq!(playlists, [("PLone", 3), ("PLtwo", 1), ("PLthree", 2)]);
        assert_eq!(
            live.playlists[0].picture.as_deref(),
            Some("https://i.ytimg.com/vi/PLone/mqdefault.jpg")
        );
        // Each comes with its videos, in the playlist's order and from
        // every page of it. The private video in PLtwo is left out.
        let videos = |playlist: &live::Playlist| -> Vec<String> {
            playlist
                .entries
                .iter()
                .map(|entry| entry.video.id.clone())
                .collect()
        };
        assert_eq!(videos(&live.playlists[0]), ["one1", "one2", "one3"]);
        assert_eq!(videos(&live.playlists[1]), ["two1"]);
        // The stream that's still to come only leads the page. The one
        // that has ended is in its playlist.
        assert_eq!(videos(&live.playlists[2]), ["three1", "ended"]);
        let first = &live.playlists[0].entries[0];
        assert_eq!(first.video.title, "Video one1");
        assert_eq!(first.description, "About one1.");
        assert_eq!(
            first.video.picture.as_deref(),
            Some("https://i.ytimg.com/vi/one1/hqdefault.jpg")
        );
        let shorts: Vec<&str> = live.shorts.iter().map(|short| short.id.as_str()).collect();
        assert_eq!(shorts, ["short1", "short2"]);
        // Thirteen requests: the channel, its uploads, their details, two
        // pages of playlists, each of the six playlists' videos (two pages
        // for one of them) and the Shorts. None of them a search.
        let asked = youtube.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 13, "{asked:?}");
        assert!(asked.iter().all(|a| !a.contains("/search")), "{asked:?}");

        // Within the minute, nothing is asked again.
        *youtube.on_air.lock().unwrap() = true;
        let soon = start + Duration::from_secs(30);
        let live = service.live(soon, noon + 30).await.unwrap();
        assert_eq!(live.feature.unwrap().state, live::State::Upcoming);
        assert_eq!(youtube.asked.lock().unwrap().len(), 13);

        // After it, only the stream is: two requests, and it's on air.
        let later = start + FRESH + Duration::from_secs(1);
        let live = service.live(later, noon + 61).await.unwrap();
        // On air, it's still not in its playlist.
        assert_eq!(videos(&live.playlists[2]), ["three1", "ended"]);
        let feature = live.feature.unwrap();
        assert_eq!(
            (feature.video.id.as_str(), feature.state),
            ("newest", live::State::Live)
        );
        assert_eq!(youtube.asked.lock().unwrap().len(), 15);

        // While YouTube turns the key down, the copy from before is used.
        *youtube.refuse.lock().unwrap() = Some(403);
        let much_later = later + FRESH_SHELVES + Duration::from_secs(1);
        let live = service.live(much_later, noon + 1_000).await.unwrap();
        assert_eq!(live.playlists.len(), 3);
        assert_eq!(live.feature.unwrap().state, live::State::Live);
    }

    #[tokio::test]
    async fn youtubes_problems_are_explained_without_the_key() {
        let (service, youtube) = live_service("@standin").await;
        *youtube.refuse.lock().unwrap() = Some(403);
        let problem = service.live(Instant::now(), 0).await.unwrap_err();
        assert_eq!(
            problem,
            "YouTube turned the request down (403, quotaExceeded): check YOUTUBE_API_KEY"
        );
        assert!(!problem.contains(YOUTUBE_KEY));
        // The page is told only that it can't be loaded.
        let service = Arc::new(service);
        let (status, headers, body) = ask(&service, "/api/live").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(headers["retry-after"], "60");
        assert_eq!(
            body,
            r#"{"problem":"The livestreams cannot be loaded right now. Please try again later."}"#
        );

        let (service, _) = live_service("@nobody").await;
        assert_eq!(
            service.live(Instant::now(), 0).await.unwrap_err(),
            "YouTube has no channel called @nobody: check YOUTUBE_CHANNEL"
        );
    }

    #[tokio::test]
    async fn the_homepage_gets_who_writes_the_tales() {
        let (service, ghost) = service().await;
        let (status, headers, body) = ask(&service, "/api/tales/author").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(headers["x-robots-tag"], "noindex");
        let author: tales::Author = serde_json::from_str(&body).unwrap();
        assert_eq!(author.name, "Sigrid Halvorsen");
        assert_eq!(
            author.bio.as_deref(),
            Some("A Master Artisan of Sagittarius.")
        );
        // Her picture comes through the site, as a tale's pictures do.
        let picture = author.picture.unwrap();
        assert_eq!(picture.src, "/tales/images/2026/12/sigrid.webp");
        assert!(picture.srcset.unwrap().contains("/tales/images/size/w600/"));
        // Asked for again within a quarter of an hour, Ghost isn't.
        let before = ghost.asked.lock().unwrap().len();
        assert_eq!(ask(&service, "/api/tales/author").await.0, StatusCode::OK);
        assert_eq!(ghost.asked.lock().unwrap().len(), before);

        // Without Ghost's key there's nobody to ask.
        let service = Arc::new(Service::new(None, None, None, site()));
        assert_eq!(
            ask(&service, "/api/tales/author").await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
}
