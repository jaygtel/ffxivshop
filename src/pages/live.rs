//! The Live page: Tales From Eorzea: Live, the livestreams. Everything on
//! it comes from YouTube: the tales service (tales/src/youtube.rs) reads the
//! channel there, and the page asks the service, never YouTube itself.
//! core/src/live.rs, in shop-core, has what the page and the service share.
//!
//! The stream that's live leads the page, or else the next one scheduled, or
//! else the newest one that has ended. The page asks the service again every
//! minute while it's open, so a scheduled stream becomes the live one
//! without a reload. Beneath it are the channel's playlists, then its
//! Shorts.
//!
//! A playlist opens in the theatre, over the whole site (`PlaylistTheatre`),
//! and the address says which one is open, so Back closes it and the address
//! can be shared.
//!
//! Nothing loads from YouTube's player until the visitor presses play, or
//! opens a playlist: each video is its picture and a play button until then.
//! Only one plays at a time. Each can be opened on YouTube instead.

use crate::api::Shop;
use crate::browser;
use crate::components::{ArrowRightIcon, Footer, Theatre, TheatreAddress};
use crate::live::{self, Live, Playlist, PlaylistVideo, State, Video};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::time::Duration;

/// How long the page waits for the tales service.
const WAIT_MS: i32 = 15_000;
/// How often the page asks the service again while it's open. The service
/// keeps the stream for as long (tales/src/main.rs), so a stream going live
/// shows within two minutes at most.
const ASK_EVERY: Duration = Duration::from_secs(60);
/// How often the time left until a stream is worked out again.
const COUNT_EVERY: Duration = Duration::from_secs(20);

/// What the page says when there's nothing to show.
const CANNOT_LOAD: &str = "The livestreams cannot be loaded right now. Please try again later.";
const NO_STREAMS: &str = "There are no livestreams yet.";
const SAMPLE: &str = " The stream, playlists and Shorts here are examples, and nothing plays. Set YOUTUBE_CHANNEL and YOUTUBE_API_KEY in .env to show your own channel.";

/// How far a finger or the mouse has to move sideways to change the panel of
/// a playlist's grid, and how far it can move and still be a press, in
/// pixels: as in the footer (src/components/footer.rs).
const SWIPE: f64 = 48.0;
const SLOP: f64 = 8.0;

/// What YouTube's player may do inside the page.
const PLAYER_MAY: &str = "accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share";

/// What is playing: at most one player on the page at a time, so starting
/// one stops the one before. Each player has a key of its own.
#[derive(Clone, Copy)]
struct Playing(RwSignal<Option<String>>);

/// How long until a stream starts, in words: "in 2 days and 3 hours".
/// `seconds` is how long is left, and is below zero once the start has
/// passed.
pub(super) fn time_left(seconds: f64) -> String {
    if seconds <= 0.0 {
        return "any moment now".to_string();
    }
    // Rounded up, so "in 1 minute" lasts until the start.
    let minutes = (seconds / 60.0).ceil() as u64;
    let unit = |count: u64, name: &str| {
        if count == 1 {
            format!("1 {name}")
        } else {
            format!("{count} {name}s")
        }
    };
    let (days, hours, left) = (minutes / 1_440, minutes % 1_440 / 60, minutes % 60);
    match (days, hours, left) {
        (0, 0, left) => format!("in {}", unit(left, "minute")),
        (0, hours, 0) => format!("in {}", unit(hours, "hour")),
        (0, hours, left) => format!("in {} and {}", unit(hours, "hour"), unit(left, "minute")),
        (days, 0, _) => format!("in {}", unit(days, "day")),
        (days, hours, _) => format!("in {} and {}", unit(days, "day"), unit(hours, "hour")),
    }
}

/// The feature's heading, by where the stream is in its life.
pub(super) fn heading(state: State) -> &'static str {
    match state {
        State::Live => "Live now",
        State::Upcoming => "Next stream",
        State::Ended => "Latest stream",
    }
}

/// "1 video" or "12 videos".
fn videos(count: u32) -> String {
    if count == 1 {
        "1 video".to_string()
    } else {
        format!("{count} videos")
    }
}

/// Which of a playlist's videos is playing: "Video 2 of 8". `place` is
/// counted from 0.
fn at_video(place: usize, count: u32) -> String {
    format!("Video {} of {count}", place + 1)
}

/// A video's picture, or a little of the night sky with a diamond without
/// one (as a tale's card has).
fn picture_view(picture: Option<String>) -> impl IntoView {
    match picture {
        Some(src) => {
            view! { <img class="live-picture" src=src alt="" loading="lazy" decoding="async" /> }
                .into_any()
        }
        None => view! { <span class="tale-picture-none" aria-hidden="true"></span> }.into_any(),
    }
}

/// How often the page asks YouTube's player to say what it's doing, until
/// the player first answers, and how many times it asks before giving up.
const LISTEN_EVERY: Duration = Duration::from_millis(500);
const LISTEN_TRIES: u32 = 20;

/// A video or a playlist in its frame: its picture and a play button, until
/// the visitor presses play, then YouTube's player in its place. `key` is
/// the player's own; `address` is where YouTube's player is, or None when
/// there's nothing to play (the sample).
///
/// With `heard`, the page follows the player: once the player has loaded
/// it's asked to say what it's doing (`live::PLAYER_LISTEN`), and `heard`
/// gets each thing it says, as JSON (`live::PlayerSaid`). The player's
/// address has to allow that (`live::list_player_address`). With `ask`, the
/// page directs the player: whatever is put there is said to the player
/// (`live::player_play_at`), once, and taken out again.
#[component]
fn Player(
    key: String,
    address: Option<String>,
    title: String,
    picture: Option<String>,
    #[prop(optional, into)] heard: Option<Callback<String>>,
    #[prop(optional)] ask: Option<RwSignal<Option<String>>>,
) -> impl IntoView {
    let Playing(playing) = expect_context::<Playing>();
    let frame = NodeRef::<leptos::html::Iframe>::new();
    if let Some(ask) = ask {
        Effect::new(move |_| {
            let Some(message) = ask.get() else {
                return;
            };
            if let Some(frame) = frame.get_untracked() {
                browser::tell_frame(&frame, &message, live::PLAYER_ORIGIN);
            }
            ask.set(None);
        });
    }
    // Whether the player has said anything yet, and the asking until it has.
    let answered = StoredValue::new(false);
    let asking = StoredValue::new(None::<IntervalHandle>);
    let stop_asking = move || {
        if let Some(asking) = asking.try_update_value(Option::take).flatten() {
            asking.clear();
        }
    };
    if let Some(heard) = heard {
        let listener = window_event_listener(leptos::ev::message, move |event| {
            let Some(frame) = frame.get_untracked() else {
                return;
            };
            if let Some(said) = browser::from_frame(&event, &frame, live::PLAYER_ORIGIN) {
                answered.set_value(true);
                heard.run(said);
            }
        });
        on_cleanup(move || {
            listener.remove();
            stop_asking();
        });
    }
    // The player only starts talking once it's asked, and it can't hear
    // until its own code has started, which is some time after it loads. So
    // it's asked until it answers.
    let loaded = move |_| {
        if heard.is_none() {
            return;
        }
        stop_asking();
        answered.set_value(false);
        let tries = StoredValue::new(0_u32);
        let ask = move || {
            let asked = tries.get_value();
            tries.set_value(asked + 1);
            if answered.get_value() || asked >= LISTEN_TRIES {
                stop_asking();
            } else if let Some(frame) = frame.get_untracked() {
                browser::tell_frame(&frame, live::PLAYER_LISTEN, live::PLAYER_ORIGIN);
            }
        };
        ask();
        asking.set_value(set_interval_with_handle(ask, LISTEN_EVERY).ok());
    };
    let this = key.clone();
    let on_now = move || playing.with(|playing| playing.as_deref() == Some(this.as_str()));
    let label = format!("Play {title}");
    let frame_title = title.clone();
    view! {
        <div class="live-player">
            {move || match (on_now(), address.clone()) {
                (true, Some(address)) => {
                    view! {
                        <iframe
                            node_ref=frame
                            on:load=loaded
                            src=address
                            title=frame_title.clone()
                            allow=PLAYER_MAY
                            allowfullscreen=true
                            // YouTube's player needs to know which site it's on.
                            referrerpolicy="strict-origin-when-cross-origin"
                        ></iframe>
                    }
                        .into_any()
                }
                (_, Some(_)) => {
                    let key = key.clone();
                    view! {
                        {picture_view(picture.clone())}
                        <button
                            type="button"
                            class="live-play"
                            aria-label=label.clone()
                            on:click=move |_| playing.set(Some(key.clone()))
                        >
                            <span class="live-play-mark" aria-hidden="true"></span>
                        </button>
                    }
                        .into_any()
                }
                (_, None) => picture_view(picture.clone()).into_any(),
            }}
        </div>
    }
}

/// A link to the same thing on YouTube, in a new tab. Nothing when there's
/// nowhere to go (the sample).
fn on_youtube(address: Option<String>, words: &'static str) -> impl IntoView {
    address.map(|address| {
        view! {
            <a class="btn live-elsewhere" href=address target="_blank" rel="noopener noreferrer">
                {words}
            </a>
        }
    })
}

/// When a stream starts, started or was: the time in the visitor's own time
/// zone, and for one still to come, how long is left. `now` is the time, in
/// milliseconds since 1970.
fn when_view(state: State, starts: Option<String>, now: RwSignal<f64>) -> Option<AnyView> {
    Some(match state {
        State::Upcoming => {
            let starts = starts?;
            let at = browser::milliseconds(&starts)?;
            // The time zone stays on the line with the time.
            let written = browser::local_time(&starts, false)?;
            let written = match written.rsplit_once(' ') {
                Some((time, zone)) => format!("{time}\u{a0}{zone}"),
                None => written,
            };
            view! {
                <p class="live-when">
                    <time datetime=starts>{written}</time>
                    <span class="tale-dot" aria-hidden="true">
                        "◆"
                    </span>
                    <span class="live-left">{move || time_left((at - now.get()) / 1000.0)}</span>
                </p>
            }
            .into_any()
        }
        State::Live => view! { <p class="live-when">"On air now."</p> }.into_any(),
        State::Ended => {
            let starts = starts?;
            let written = browser::local_time(&starts, true)?;
            view! { <p class="live-when">"Streamed on " <time datetime=starts>{written}</time> "."</p> }
            .into_any()
        }
    })
}

/// The stream that leads the page. `status` is where it is in its life and
/// when it starts, which change under the same video when it goes live: the
/// heading and the time follow, and the player is left alone, so a stream
/// someone is already watching keeps playing.
fn feature_view(
    video: Video,
    status: Memo<Option<(State, Option<String>)>>,
    now: RwSignal<f64>,
) -> impl IntoView {
    let state = move || status.with(|status| status.as_ref().map(|(state, _)| *state));
    let live = move || state() == Some(State::Live);
    view! {
        <section class="window live-feature" class:on-air=live aria-labelledby="live-feature-title">
            <header class="window-title">
                <h2 id="live-feature-title">{move || state().map(heading)}</h2>
                {move || {
                    live()
                        .then(|| {
                            view! {
                                <span class="live-mark">
                                    <span class="live-dot" aria-hidden="true"></span>
                                    "Live"
                                </span>
                            }
                        })
                }}
            </header>
            <div class="window-body">
                <Player
                    key=format!("feature-{}", video.id)
                    address=live::player_address(&video.id)
                    title=video.title.clone()
                    picture=video.picture.clone()
                />
                <div class="live-details">
                    <h3 class="live-title">{video.title.clone()}</h3>
                    {move || {
                        status.get().and_then(|(state, starts)| when_view(state, starts, now))
                    }}
                    {on_youtube(live::watch_address(&video.id), "Watch on YouTube")}
                </div>
            </div>
        </section>
    }
}

/// A playlist's own player: no two share one.
fn playlist_key(id: &str) -> String {
    format!("playlist-{id}")
}

/// The playlists: a card for each, which opens the playlist in the theatre by
/// going to its address (`PlaylistTheatre`). The theatre is told when a card
/// is pressed, so it knows the visitor opened it on this page.
fn playlists_view(playlists: Vec<Playlist>, theatre: TheatreAddress) -> impl IntoView {
    let Playing(playing) = expect_context::<Playing>();
    let count = playlists.len();
    let cards = playlists
        .into_iter()
        .map(|playlist| {
            let address = live::playlist_page_address(&playlist.id);
            let key = playlist_key(&playlist.id);
            // The press itself is what lets its video start with sound. One
            // that opens the playlist somewhere else, such as in a new tab,
            // starts nothing here.
            let pressed = move |event: leptos::ev::MouseEvent| {
                if event.button() != 0
                    || event.ctrl_key()
                    || event.meta_key()
                    || event.shift_key()
                    || event.alt_key()
                {
                    return;
                }
                theatre.pressed();
                playing.set(Some(key.clone()));
            };
            // The name is cut short after two lines (the styles), inside the
            // link, as a link's own words can't be.
            let name = view! { <span class="live-card-name">{playlist.title.clone()}</span> };
            let title = match address {
                // Opening the theatre leaves the page where it is.
                Some(address) => view! {
                    <a class="live-card-open" href=address data-noscroll=true on:click=pressed>
                        {name}
                    </a>
                }
                .into_any(),
                None => name.into_any(),
            };
            view! {
                <li class="window live-card">
                    <div class="tale-picture">{picture_view(playlist.picture.clone())}</div>
                    <div class="tale-card-body">
                        <h3 class="tale-card-title" title=playlist.title.clone()>
                            {title}
                        </h3>
                        <p class="tale-meta">{videos(playlist.videos)}</p>
                    </div>
                </li>
            }
        })
        .collect_view();
    view! {
        <section class="live-shelf" aria-labelledby="live-playlists-title">
            <header class="live-shelf-title">
                <h2 id="live-playlists-title">"Playlists"</h2>
                <span class="count">{count}</span>
            </header>
            <ul class="live-cards">{cards}</ul>
        </section>
    }
}

/// A playlist in the theatre (`Theatre`): its player, which of its videos is
/// playing, and a grid of every video in it. The playlist that's open is the one the
/// address asks for (`/live?playlist=…`), when the page has it.
///
/// Pressing a card plays at once. Someone arriving by the address has
/// pressed nothing, and a browser won't start a video's sound for them, so
/// they get the playlist's picture and the play button.
///
/// The theatre never scrolls. `live::lay_out_playlist` works out, from the
/// room there is, how big the player is and how many videos the grid shows.
/// Pressing one plays it. The rest are on further panels, changed by swiping
/// or by the diamonds under the grid, and the grid follows the player to the
/// video playing.
///
/// Where no grid fits, a row under the player steps to the video before and
/// the next one, and where there's room under it, the video playing is named
/// and described (`steps_view`). On a short screen, a phone held sideways,
/// the two steps are at the player's sides instead.
///
/// It's drawn once, outside the playlists' own view, which is drawn again
/// whenever the playlists change: the theatre has to stay open and keep
/// playing then.
#[component]
fn PlaylistTheatre(playlists: Memo<Vec<Playlist>>, address: TheatreAddress) -> impl IntoView {
    let Playing(playing) = expect_context::<Playing>();
    let open = Memo::new(move |_| {
        let id = address.wanted.get()?;
        playlists.with(|playlists| playlists.iter().find(|playlist| playlist.id == id).cloned())
    });
    // Its ID alone, so the player isn't drawn again under someone watching
    // when only the playlist's videos or count change.
    let open_id =
        Memo::new(move |_| open.with(|open| open.as_ref().map(|playlist| playlist.id.clone())));
    let videos_in = Memo::new(move |_| {
        open.with(|open| open.as_ref().map_or(0, |playlist| playlist.entries.len()))
    });

    // Which of the open playlist's videos the player is on, counted from 0,
    // once the player has said. It moves on by itself, so the page listens.
    let now_playing = RwSignal::new(None::<usize>);
    // What the page has to say to the player, and the video a press asked
    // for before the player had started: it's asked for once it answers.
    let ask = RwSignal::new(None::<String>);
    let wanted = StoredValue::new(None::<usize>);
    let heard = move |said: String| {
        if let Some(place) = wanted.try_update_value(Option::take).flatten() {
            ask.set(Some(live::player_play_at(place)));
        }
        let Ok(said) = serde_json::from_str::<live::PlayerSaid>(&said) else {
            return;
        };
        let place = open.with_untracked(|open| {
            let videos = &open.as_ref()?.entries;
            // By the video it holds, as that can't be out of step with the
            // page's own list. Else by its place in its list.
            said.video()
                .and_then(|id| videos.iter().position(|entry| entry.video.id == id))
                .or_else(|| said.place().filter(|place| *place < videos.len()))
        });
        if place.is_some() && now_playing.get_untracked() != place {
            now_playing.set(place);
        }
    };
    // A press on a video in the grid plays it, whatever is playing. Before
    // the player has started, the press starts it, and the video is asked
    // for when the player first answers.
    let play = move |place: usize| {
        if now_playing.get_untracked().is_some() {
            ask.set(Some(live::player_play_at(place)));
        } else if let Some(id) = open_id.get_untracked() {
            wanted.set_value(Some(place));
            playing.set(Some(playlist_key(&id)));
        }
    };

    // The room the theatre has for the playlist, measured, and how the
    // playlist is laid out in it.
    let room = RwSignal::new((0.0_f64, 0.0_f64));
    let watch = StoredValue::new_local(None::<browser::SizeWatch>);
    Effect::new(move |_| {
        let measure = move || {
            if let Some(rect) = browser::rect(".live-playlist") {
                let now = (rect.width(), rect.height());
                if room.get_untracked() != now {
                    room.set(now);
                }
            }
        };
        watch.set_value(browser::watch_size(".live-playlist", measure));
    });
    let laid = Memo::new(move |_| {
        let (width, height) = room.get();
        live::lay_out_playlist(width, height, videos_in.get())
    });

    // The panel of the grid that shows, counted from 0, and the way it came
    // in. It follows the player, and stays inside the panels there are.
    let panel = RwSignal::new(0_usize);
    let came = RwSignal::new("");
    let show = move |next: usize| {
        let last = laid.get_untracked().panels(videos_in.get_untracked()) - 1;
        let next = next.min(last);
        let now = panel.get_untracked();
        if next != now {
            came.set(if next > now { "left" } else { "right" });
            panel.set(next);
        }
    };
    Effect::new(move |_| {
        let each = laid.get().on_a_panel();
        let place = now_playing.get().unwrap_or(0);
        show(place.checked_div(each).unwrap_or(0));
    });

    // Nothing goes on playing where it can't be seen, and another playlist
    // starts from its own first video.
    Effect::new(move |_| {
        open_id.track();
        now_playing.set(None);
        wanted.set_value(None);
        if open_id.with(Option::is_none) {
            playing.update(|playing| {
                if playing
                    .as_deref()
                    .is_some_and(|key| key.starts_with("playlist-"))
                {
                    *playing = None;
                }
            });
        }
    });

    // Swiping the grid: left for the next panel, right for the one before,
    // stopping at each end. A press that was dragged isn't a press.
    let start = StoredValue::new(None::<(f64, f64)>);
    let dragged = StoredValue::new(false);
    let swipe_start = move |ev: leptos::ev::PointerEvent| {
        let other_button = ev.pointer_type() == "mouse" && ev.button() != 0;
        let swiping = ev.is_primary() && !other_button;
        start.set_value(swiping.then(|| (f64::from(ev.client_x()), f64::from(ev.client_y()))));
    };
    let swipe_end = move |ev: leptos::ev::PointerEvent| {
        let Some((x, y)) = start.try_update_value(Option::take).flatten() else {
            return;
        };
        let across = f64::from(ev.client_x()) - x;
        let down = f64::from(ev.client_y()) - y;
        if across.abs() >= SLOP || down.abs() >= SLOP {
            dragged.set_value(true);
            // The click, if there is one, comes straight after.
            set_timeout(move || dragged.set_value(false), Duration::ZERO);
        }
        if across.abs() >= SWIPE && across.abs() > down.abs() * 1.5 {
            if ev.pointer_type() == "mouse" {
                browser::clear_selection();
            }
            let now = panel.get_untracked();
            show(if across < 0.0 {
                now + 1
            } else {
                now.saturating_sub(1)
            });
        }
    };

    let name = Signal::derive(move || {
        open.with(|open| open.as_ref().map(|playlist| playlist.title.clone()))
    });
    // Whether there's a grid: then, which video is playing is the grid's
    // heading, as the page's own shelves have one.
    let gridded = Memo::new(move |_| laid.get().rows > 0);
    // Where the steps sit in from the theatre's sides, the close button moves
    // in to stay in line with them.
    let inset = Signal::derive(move || laid.get().inset(room.get().0));
    let sizes = move || {
        let laid = laid.get();
        format!(
            "--player-width: {:.0}px; --across: {};",
            laid.player_width,
            laid.across.max(1)
        )
    };
    view! {
        <Theatre name address inset>
            <div
                class="live-playlist"
                class:beside=move || laid.get().beside
                class:bare=move || !laid.get().line
                class:sides=move || laid.get().sides
                style=sizes
            >
                {move || {
                    open_id
                        .get()
                        .map(|id| {
                            let playlist = open.get_untracked().unwrap_or_default();
                            // The player is handed the page's own list of the
                            // playlist's videos, not the playlist on YouTube.
                            let ids: Vec<&str> =
                                playlist.entries.iter().map(|entry| entry.video.id.as_str()).collect();
                            view! {
                                <Player
                                    key=playlist_key(&id)
                                    address=live::list_player_address(&ids, &browser::site())
                                    title=playlist.title.clone()
                                    picture=playlist.picture.clone()
                                    heard
                                    ask
                                />
                            }
                        })
                }}
                {move || {
                    open.get()
                        .map(|playlist| {
                            let words = move || match now_playing.get() {
                                Some(place) => at_video(place, playlist.videos),
                                None => videos(playlist.videos),
                            };
                            if laid.get().steps {
                                let about = laid.get().about;
                                steps_view(playlist, now_playing, about, play).into_any()
                            } else if gridded.get() {
                                view! {
                                    <header class="live-shelf-title live-grid-title">
                                        // "3 Videos", as a heading is written.
                                        <h3 class:counting=move || now_playing.get().is_none()>
                                            {words}
                                        </h3>
                                    </header>
                                }
                                    .into_any()
                            } else {
                                view! {
                                    <div class="live-details">
                                        <p class="live-when">{words}</p>
                                    </div>
                                }
                                    .into_any()
                            }
                        })
                }}
                // The grid: the videos of the panel that shows. A playlist of
                // one video, and a screen with room only for the player, have
                // none.
                {move || {
                    let laid = laid.get();
                    let each = laid.on_a_panel();
                    let entries = open.with(|open| {
                        open.as_ref().map(|playlist| playlist.entries.clone()).unwrap_or_default()
                    });
                    (each > 0 && entries.len() > 1)
                        .then(|| {
                            let panels = laid.panels(entries.len());
                            let first = panel.get().min(panels - 1) * each;
                            let cards = entries
                                .into_iter()
                                .enumerate()
                                .skip(first)
                                .take(each)
                                .map(|(place, entry)| {
                                    grid_card(
                                        entry,
                                        move || now_playing.get() == Some(place),
                                        move || {
                                            if !dragged.get_value() {
                                                play(place);
                                            }
                                        },
                                    )
                                })
                                .collect_view();
                            let diamonds = (panels > 1).then(|| {
                                let dots = (0..panels)
                                    .map(|each| {
                                        view! {
                                            // The footer's diamonds, drawn the same.
                                            <button
                                                type="button"
                                                class="footer-dot"
                                                aria-label=format!(
                                                    "Show videos, panel {} of {panels}",
                                                    each + 1,
                                                )
                                                aria-current=move || {
                                                    (panel.get() == each).then_some("true")
                                                }
                                                on:click=move |_| show(each)
                                            ></button>
                                        }
                                    })
                                    .collect_view();
                                view! { <div class="live-grid-dots">{dots}</div> }
                            });
                            view! {
                                <ul
                                    class="live-grid"
                                    data-came=move || came.get()
                                    on:pointerdown=swipe_start
                                    on:pointerup=swipe_end
                                    on:pointercancel=move |_| start.set_value(None)
                                >
                                    {cards}
                                </ul>
                                {diamonds}
                            }
                        })
                }}
            </div>
        </Theatre>
    }
}

/// What stands in for a playlist's grid where none fits: a row under the
/// player with a round button to the video before, which video this is, and
/// a round button to the next. Both buttons are always there, so the two
/// sides stay in balance: one with no video to go to is switched off, and
/// the styles dim it, and if it had the keyboard's focus the other button
/// takes it. With `about`, there's room under the row to name and
/// describe the video: its title, and the start of its description when it
/// has one.
///
/// On a short screen the styles put the two buttons at the player's sides and
/// leave out which video this is (class `sides` in
/// assets/scss/pages/_live.scss): what's drawn here is the same.
///
/// Before the player has started, the first video is the one it will play.
fn steps_view(
    playlist: Playlist,
    now_playing: RwSignal<Option<usize>>,
    about: bool,
    play: impl Fn(usize) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let count = playlist.entries.len();
    let place = move || now_playing.get().unwrap_or(0).min(count.saturating_sub(1));
    let before = NodeRef::<leptos::html::Button>::new();
    let after = NodeRef::<leptos::html::Button>::new();
    let step = move |back: bool| {
        let (this, other) = if back {
            (before, after)
        } else {
            (after, before)
        };
        // The video a step goes to: none before the first or after the last.
        let to = move || {
            if back {
                place().checked_sub(1)
            } else {
                Some(place() + 1).filter(|to| *to < count)
            }
        };
        // A step that switches off while it holds the keyboard's focus hands
        // it to the other step: a switched-off button can't be pressed, so
        // the keyboard would be left on a button that does nothing. The
        // handing over waits a frame, for the other step to be switched on.
        Effect::new(move |_| {
            let held = this
                .get_untracked()
                .is_some_and(|this| browser::has_focus(&this));
            if to().is_none() && held {
                request_animation_frame(move || {
                    if let Some(other) = other.get_untracked() {
                        let _ = other.focus();
                    }
                });
            }
        });
        view! {
            <button
                node_ref=this
                type="button"
                class="btn btn-round live-step"
                class:live-step-back=back
                aria-label=if back { "Previous video" } else { "Next video" }
                disabled=move || to().is_none()
                on:click=move |_| {
                    if let Some(to) = to() {
                        play(to);
                    }
                }
            >
                <ArrowRightIcon />
            </button>
        }
    };
    let entries = StoredValue::new(playlist.entries);
    let videos = playlist.videos;
    let said = move || {
        let entry =
            about.then(|| entries.with_value(|entries| entries.get(place()).cloned()))??;
        let described = (!entry.description.is_empty())
            .then(|| view! { <p class="live-about-words">{entry.description}</p> });
        Some(view! {
            <div class="live-about">
                <h3 class="live-about-title">{entry.video.title}</h3>
                {described}
            </div>
        })
    };
    view! {
        <div class="live-steps">
            <span class="live-step-place">{step(true)}</span>
            <p class="live-when">{move || at_video(place(), videos)}</p>
            <span class="live-step-place">{step(false)}</span>
        </div>
        {said}
    }
}

/// A video in a playlist's grid: its picture and title, which play it when
/// pressed. The one the player is on is marked, in words as well as by its
/// frame.
fn grid_card(
    entry: PlaylistVideo,
    playing: impl Fn() -> bool + Copy + Send + Sync + 'static,
    pressed: impl Fn() + 'static,
) -> impl IntoView {
    view! {
        <li class="live-grid-card" class:playing=playing>
            <button
                type="button"
                class="live-grid-play"
                aria-current=move || playing().then_some("true")
                on:click=move |_| pressed()
            >
                <span class="tale-picture">
                    {picture_view(entry.video.picture)}
                    {move || playing().then(|| view! { <span class="live-now">"Playing now"</span> })}
                </span>
                <span class="live-card-name">{entry.video.title}</span>
            </button>
        </li>
    }
}

/// The Shorts: each in its own upright frame, playing where it is.
fn shorts_view(shorts: Vec<Video>) -> impl IntoView {
    let cards = shorts
        .into_iter()
        .map(|short| {
            view! {
                <li class="live-short">
                    <Player
                        key=format!("short-{}", short.id)
                        address=live::player_address(&short.id)
                        title=short.title.clone()
                        picture=short.picture.clone()
                    />
                    <h3 class="live-short-title">{short.title.clone()}</h3>
                    {on_youtube(live::watch_address(&short.id), "Watch on YouTube")}
                </li>
            }
        })
        .collect_view();
    view! {
        <section class="live-shelf" aria-labelledby="live-shorts-title">
            <header class="live-shelf-title">
                <h2 id="live-shorts-title">"Shorts"</h2>
            </header>
            <ul class="live-shorts">{cards}</ul>
        </section>
    }
}

/// /live: the livestreams, the playlists and the Shorts.
#[component]
pub fn LivePage(shop: &'static Shop) -> impl IntoView {
    let loaded = RwSignal::new(None::<Live>);
    let failed = RwSignal::new(false);
    let now = RwSignal::new(browser::now());
    provide_context(Playing(RwSignal::new(None)));
    // Which playlist is open in the theatre, kept in the address.
    let theatre = TheatreAddress::new(live::ADDRESS, live::PLAYLIST_KEY);

    // Asks the service. A later answer that fails leaves the page as it is:
    // only the first has nothing to fall back on.
    let ask = move || {
        spawn_local(async move {
            let answer = match browser::get_text(live::API_ADDRESS, WAIT_MS).await {
                Some((200, text)) => serde_json::from_str::<Live>(&text).ok(),
                _ => None,
            };
            match answer {
                // Only when something changed, so a video someone is
                // watching isn't drawn again under them.
                Some(answer) => {
                    if loaded.with_untracked(|loaded| loaded.as_ref() != Some(&answer)) {
                        loaded.set(Some(answer));
                    }
                    failed.set(false);
                }
                None => failed.set(true),
            }
        });
    };
    ask();
    // Not while the page is out of sight, but straight away on coming back.
    let again = move || {
        if !browser::page_hidden() {
            ask();
        }
    };
    let asking = set_interval_with_handle(again, ASK_EVERY).ok();
    let on_return = window_event_listener_untyped("visibilitychange", move |_| again());
    let counting = set_interval_with_handle(move || now.set(browser::now()), COUNT_EVERY).ok();
    on_cleanup(move || {
        for timer in [asking, counting].into_iter().flatten() {
            timer.clear();
        }
        on_return.remove();
    });

    // Under the page's name while there's nothing to show.
    let status = move || {
        if loaded.with(Option::is_some) {
            return None;
        }
        Some(if failed.get() {
            view! {
                <p class="tales-status" role="alert">
                    {CANNOT_LOAD}
                </p>
            }
            .into_any()
        } else {
            view! {
                <p class="tales-status" role="status">
                    "Loading the livestreams…"
                </p>
            }
            .into_any()
        })
    };
    let sample = move || {
        loaded
            .with(|loaded| loaded.as_ref().is_some_and(|live| live.sample))
            .then(|| {
                view! {
                    <p class="demo-notice" role="note">
                        <strong>"Sample content."</strong>
                        {SAMPLE}
                    </p>
                }
            })
    };
    let channel = move || {
        loaded.with(|loaded| {
            let live = loaded.as_ref()?;
            Some(on_youtube(
                live::channel_address(&live.channel),
                "See the whole channel on YouTube",
            ))
        })
    };
    let nothing = move || {
        loaded
            .with(|loaded| {
                loaded.as_ref().is_some_and(|live| {
                    live.feature.is_none() && live.playlists.is_empty() && live.shorts.is_empty()
                })
            })
            .then(|| view! { <p class="tales-status">{NO_STREAMS}</p> })
    };
    // Each part is drawn again only when its own content changes.
    let feature = move || loaded.with(|l| l.as_ref().and_then(|l| l.feature.clone()));
    let video = Memo::new(move |_| feature().map(|stream| stream.video));
    let life = Memo::new(move |_| feature().map(|stream| (stream.state, stream.starts)));
    let playlists = Memo::new(move |_| {
        loaded.with(|l| l.as_ref().map(|l| l.playlists.clone()).unwrap_or_default())
    });
    let shorts = Memo::new(move |_| {
        loaded.with(|l| l.as_ref().map(|l| l.shorts.clone()).unwrap_or_default())
    });

    view! {
        <div class="page live-page">
            <main class="live">
                <section class="window live-window" aria-labelledby="live-title">
                    <header class="window-title">
                        <h1 id="live-title">{live::NAME}</h1>
                    </header>
                    <div class="window-body">
                        <p class="tales-about">{live::ABOUT}</p>
                        {sample}
                        {status}
                        {nothing}
                        {channel}
                    </div>
                </section>
                {move || video.get().map(|video| feature_view(video, life, now))}
                {move || {
                    let playlists = playlists.get();
                    (!playlists.is_empty()).then(|| playlists_view(playlists, theatre))
                }}
                {move || {
                    let shorts = shorts.get();
                    (!shorts.is_empty()).then(|| shorts_view(shorts))
                }}
            </main>
            <PlaylistTheatre playlists address=theatre />
        </div>
        <Footer shop />
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_video_playing_is_named_by_its_place() {
        assert_eq!(at_video(0, 8), "Video 1 of 8");
        assert_eq!(at_video(7, 8), "Video 8 of 8");
        assert_eq!(videos(1), "1 video");
        assert_eq!(videos(8), "8 videos");
    }

    #[test]
    fn the_time_left_is_said_in_words() {
        assert_eq!(time_left(-5.0), "any moment now");
        assert_eq!(time_left(0.0), "any moment now");
        assert_eq!(time_left(20.0), "in 1 minute");
        assert_eq!(time_left(60.0), "in 1 minute");
        assert_eq!(time_left(61.0), "in 2 minutes");
        assert_eq!(time_left(3_600.0), "in 1 hour");
        assert_eq!(time_left(3_660.0), "in 1 hour and 1 minute");
        assert_eq!(
            time_left(7.0 * 3_600.0 + 25.0 * 60.0),
            "in 7 hours and 25 minutes"
        );
        assert_eq!(time_left(86_400.0), "in 1 day");
        assert_eq!(time_left(86_400.0 + 1_800.0), "in 1 day");
        assert_eq!(
            time_left(2.0 * 86_400.0 + 3.0 * 3_600.0 + 60.0),
            "in 2 days and 3 hours"
        );
    }

    #[test]
    fn the_stream_is_named_by_where_it_is() {
        assert_eq!(heading(State::Live), "Live now");
        assert_eq!(heading(State::Upcoming), "Next stream");
        assert_eq!(heading(State::Ended), "Latest stream");
        assert_eq!(videos(1), "1 video");
        assert_eq!(videos(12), "12 videos");
    }

    #[test]
    fn the_pages_own_words_are_plain_english() {
        for words in [CANNOT_LOAD, NO_STREAMS, SAMPLE] {
            assert!(!words.contains("n't"), "{words}");
        }
    }
}
