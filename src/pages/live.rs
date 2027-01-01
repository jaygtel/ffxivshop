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

/// What the part of the theatre that describes the video playing is called,
/// for someone who can't see it.
const ABOUT_VIDEO: &str = "About this video";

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

/// A playlist in the theatre (`Theatre`): its player, the playlist's videos,
/// and what's playing, in words. The playlist that's open is the one the
/// address asks for (`/live?playlist=…`), when the page has it.
///
/// Pressing a video plays it at once. Someone arriving by the address has
/// pressed nothing, and a browser won't start a video's sound for them, so
/// they get the playlist's picture and the play button.
///
/// The theatre never scrolls. `live::arrange_playlist` works out, from the
/// room there is, how big the player is, where the videos and the words go,
/// and how many videos show. The ones that show follow the player through
/// the playlist, a group at a time.
///
/// The words are the video's title, its description, and the steps to the
/// video before and the next one (`words_view`). The description is the one
/// part that scrolls, and the steps stay at the foot of the words. A very
/// wide window has the start of the description in a box instead, over the
/// videos (`box_view`). On a short screen, a phone held sideways, there are
/// only the two steps, at the player's sides.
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
    // A press on a video, or on a step, plays it, whatever is playing. Before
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
    // playlist is arranged in it.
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
    let arranged = Memo::new(move |_| {
        let (width, height) = room.get();
        live::arrange_playlist(width, height, videos_in.get())
    });
    // The videos that show: the group the player is in, so they only change
    // when it leaves that group. Before it has started, the first group.
    let showing = Memo::new(move |_| {
        arranged
            .get()
            .showing(now_playing.get().unwrap_or(0), videos_in.get())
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

    let name = Signal::derive(move || {
        open.with(|open| open.as_ref().map(|playlist| playlist.title.clone()))
    });
    // On a short screen the steps sit in from the theatre's sides, and in a
    // very wide window everything does. The close button moves in to stay
    // in line with them.
    let inset = Signal::derive(move || {
        let (width, height) = room.get();
        let arranged = arranged.get();
        if arranged.shape == live::Shape::Sideways {
            live::lay_out_playlist(width, height, videos_in.get()).inset(width)
        } else {
            arranged.side()
        }
    });
    // On the widest windows the theatre's name is at its biggest, as the
    // video's title and the place are (class big).
    let big = Signal::derive(move || arranged.get().big);
    // Whether a very wide window has the whole description open in the
    // place of its videos (class reading): `box_view` opens and closes it.
    let reading = RwSignal::new(false);
    let sizes = move || {
        let arranged = arranged.get();
        format!(
            "--player-width: {:.0}px; --across: {}; --rows: {}; --box: {:.2}px; --edge: {:.2}px;",
            arranged.player_width,
            arranged.across.max(1),
            arranged.rows.max(1),
            arranged.box_height,
            arranged.edge
        )
    };
    view! {
        <Theatre name address inset big>
            <div
                class="live-playlist"
                class:upright=move || arranged.get().shape == live::Shape::Upright
                class:tall=move || arranged.get().shape == live::Shape::Tall
                class:column=move || arranged.get().shape == live::Shape::Column
                class:wide=move || arranged.get().shape == live::Shape::Wide
                class:big=move || arranged.get().big
                class:reading=move || reading.get()
                class:sides=move || {
                    let arranged = arranged.get();
                    arranged.shape == live::Shape::Sideways && arranged.steps
                }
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
                // The playlist's videos: the group that shows, as cards or
                // as their pictures alone. Pressing one plays it.
                {move || {
                    let arranged = arranged.get();
                    let (first, end) = showing.get();
                    (end > first)
                        .then(|| {
                            let entries = open.with(|open| {
                                open.as_ref().map(|playlist| playlist.entries.clone()).unwrap_or_default()
                            });
                            let cards = entries
                                .into_iter()
                                .enumerate()
                                .skip(first)
                                .take(end - first)
                                .map(|(place, entry)| {
                                    video_card(
                                        entry,
                                        move || now_playing.get().unwrap_or(0) == place,
                                        move || play(place),
                                    )
                                })
                                .collect_view();
                            view! {
                                <ul
                                    class="live-videos"
                                    class:pictures=arranged.videos == live::Videos::Pictures
                                    class:fitted=arranged.fitted
                                >
                                    {cards}
                                </ul>
                            }
                        })
                }}
                // What's playing, in words, with the steps. On a short
                // screen, the steps alone.
                {move || {
                    open.get()
                        .map(|playlist| {
                            let arranged = arranged.get();
                            if arranged.shape == live::Shape::Sideways {
                                arranged
                                    .steps
                                    .then(|| {
                                        steps_view(
                                            playlist.entries.len(),
                                            playlist.videos,
                                            now_playing,
                                            play,
                                        )
                                    })
                                    .into_any()
                            } else if arranged.shape == live::Shape::Wide {
                                box_view(playlist, now_playing, reading, play).into_any()
                            } else {
                                words_view(playlist, now_playing, arranged.steps, play).into_any()
                            }
                        })
                }}
            </div>
        </Theatre>
    }
}

/// A video's description as its paragraphs: YouTube's is plain text with a
/// new line for each, and often an empty line between them.
fn paragraphs(description: &str) -> Vec<String> {
    description
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What's playing, in words: the video's title over a line of its own, the
/// whole of its description, and, with `steps`, the row of steps to the
/// video before and the next one, at the foot. The description is the one
/// part that scrolls, and the keyboard can reach it to scroll it. The steps
/// stay at the foot however short the description is, so they're in the same
/// place for every video. A video with no description has its title and the
/// steps.
///
/// Before the player has started, the first video is the one it will play.
fn words_view(
    playlist: Playlist,
    now_playing: RwSignal<Option<usize>>,
    steps: bool,
    play: impl Fn(usize) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let count = playlist.entries.len();
    let row = steps.then(|| steps_view(count, playlist.videos, now_playing, play));
    let entries = StoredValue::new(playlist.entries);
    let entry = Memo::new(move |_| {
        let place = now_playing.get().unwrap_or(0).min(count.saturating_sub(1));
        entries.with_value(|entries| entries.get(place).cloned())
    });
    let described = move || {
        let paragraphs = entry.with(|entry| {
            entry
                .as_ref()
                .map(|entry| paragraphs(&entry.description))
                .unwrap_or_default()
        });
        (!paragraphs.is_empty()).then(|| {
            let paragraphs = paragraphs
                .into_iter()
                .map(|paragraph| view! { <p>{paragraph}</p> })
                .collect_view();
            view! {
                // Drawn again for each video, so it starts from its top.
                <div class="live-description" role="group" aria-label=ABOUT_VIDEO tabindex="0">
                    {paragraphs}
                </div>
            }
        })
    };
    view! {
        <div class="live-words">
            <div class="live-words-title">
                <h3>
                    {move || {
                        entry.with(|entry| entry.as_ref().map(|entry| entry.video.title.clone()))
                    }}
                </h3>
            </div>
            {described}
            {row}
        </div>
    }
}

/// What's playing in a very wide window, in words: a box with the video's
/// title over a line of its own and the first paragraph of its description,
/// and the steps. The styles put the playlist's videos between the two.
///
/// The box is one height for every video (`Arrangement::box_height`), so
/// nothing under it moves as the video changes. Where the description has
/// more than the box shows, there's a button under it for the rest: the
/// page measures whether the first paragraph fits
/// (`live::more_to_read`), once it's drawn and whenever the title takes
/// more or fewer lines, as it can when its font arrives.
///
/// The button sets `reading`, and the whole description takes the place of
/// the videos and the steps (the styles hide them, by the class the theatre
/// puts on the playlist): it scrolls there, over a button that brings the
/// videos back. They come back by themselves when the video changes, and
/// whenever the window is arranged again. Keyboard focus goes with each
/// change, to the description and back to the button that opened it, as the
/// button that was pressed is gone.
///
/// Before the player has started, the first video is the one it will play.
fn box_view(
    playlist: Playlist,
    now_playing: RwSignal<Option<usize>>,
    reading: RwSignal<bool>,
    play: impl Fn(usize) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let count = playlist.entries.len();
    let row = steps_view(count, playlist.videos, now_playing, play);
    let entries = StoredValue::new(playlist.entries);
    let entry = Memo::new(move |_| {
        let place = now_playing.get().unwrap_or(0).min(count.saturating_sub(1));
        entries.with_value(|entries| entries.get(place).cloned())
    });
    // Whether there's more of the description than the box shows.
    let more = RwSignal::new(false);
    let measure = move || {
        // While the whole description is open there's no first paragraph on
        // the page to measure, and what was found before still stands.
        if reading.get_untracked() {
            return;
        }
        let paragraphs = entry.with_untracked(|entry| {
            entry
                .as_ref()
                .map(|entry| paragraphs(&entry.description).len())
                .unwrap_or_default()
        });
        // The paragraph's whole height, and the room the box has for it
        // with no button under it.
        let whole = browser::heights(".live-start").map(|(_, whole)| whole);
        let room = browser::heights(".live-box-text").map(|(room, _)| room);
        let now = live::more_to_read(paragraphs, whole, room);
        if more.get_untracked() != now {
            more.set(now);
        }
    };
    // Another video, or the box drawn afresh: the videos are back.
    Effect::new(move |_| {
        entry.track();
        reading.set(false);
    });
    // Measured a frame after each video is drawn, when its words are on the
    // page, again when the videos come back, and whenever the title changes
    // height.
    Effect::new(move |_| {
        entry.track();
        if !reading.get() {
            request_animation_frame(measure);
        }
    });
    let watch = StoredValue::new_local(None::<browser::SizeWatch>);
    Effect::new(move |_| {
        watch.set_value(browser::watch_size(".live-box .live-words-title", measure));
    });
    // Each waits a frame to move focus, for what it moves to to be drawn.
    let open = move |_| {
        reading.set(true);
        request_animation_frame(|| browser::focus_first(".live-box .live-description"));
    };
    let close = move |_| {
        reading.set(false);
        request_animation_frame(|| browser::focus_first(".live-more"));
    };
    let described = move || {
        let all = entry.with(|entry| {
            entry
                .as_ref()
                .map(|entry| paragraphs(&entry.description))
                .unwrap_or_default()
        });
        if all.is_empty() {
            return None;
        }
        if reading.get() {
            let all = all
                .into_iter()
                .map(|paragraph| view! { <p>{paragraph}</p> })
                .collect_view();
            return Some(
                view! {
                    <div class="live-description" role="group" aria-label=ABOUT_VIDEO tabindex="0">
                        {all}
                    </div>
                    <div class="live-back">
                        <button type="button" class="btn" on:click=close>
                            "Back to videos"
                        </button>
                    </div>
                }
                .into_any(),
            );
        }
        let first = all.into_iter().next();
        Some(
            view! {
                <div class="live-box-text" class:more=move || more.get()>
                    <p class="live-start">{first}</p>
                    {move || {
                        more.get()
                            .then(|| {
                                view! {
                                    <button type="button" class="btn live-more" on:click=open>
                                        "Read more"
                                    </button>
                                }
                            })
                    }}
                </div>
            }
            .into_any(),
        )
    };
    view! {
        <div class="live-words">
            <div class="live-box">
                <div class="live-words-title">
                    <h3>
                        {move || {
                            entry.with(|entry| entry.as_ref().map(|entry| entry.video.title.clone()))
                        }}
                    </h3>
                </div>
                {described}
            </div>
            {row}
        </div>
    }
}

/// The steps through a playlist: a row with a round button to the video
/// before, which video this is, and a round button to the next. Both
/// buttons are always there, so the two sides stay in balance: one with no
/// video to go to is switched off, and the styles dim it, and if it had the
/// keyboard's focus the other button takes it.
///
/// On a short screen the styles put the two buttons at the player's sides and
/// leave out which video this is (class `sides` in
/// assets/scss/pages/_live.scss): what's drawn here is the same.
///
/// Before the player has started, the first video is the one it will play.
fn steps_view(
    count: usize,
    videos: u32,
    now_playing: RwSignal<Option<usize>>,
    play: impl Fn(usize) + Copy + Send + Sync + 'static,
) -> impl IntoView {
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
    view! {
        <div class="live-steps">
            <span class="live-step-place">{step(true)}</span>
            <p class="live-when">{move || at_video(place(), videos)}</p>
            <span class="live-step-place">{step(false)}</span>
        </div>
    }
}

/// One of a playlist's videos: its picture and title, which play it when
/// pressed. The one the player is on is marked, in words as well as by its
/// frame. Where the styles show the picture alone, the button is still named
/// by the title.
fn video_card(
    entry: PlaylistVideo,
    playing: impl Fn() -> bool + Copy + Send + Sync + 'static,
    pressed: impl Fn() + 'static,
) -> impl IntoView {
    let title = entry.video.title.clone();
    view! {
        <li class="live-grid-card" class:playing=playing>
            <button
                type="button"
                class="live-grid-play"
                aria-label=title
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
    fn a_description_is_read_as_its_paragraphs() {
        assert_eq!(
            paragraphs("The first.\n\n  The second, after an empty line. \nThe third.\n"),
            [
                "The first.",
                "The second, after an empty line.",
                "The third."
            ]
        );
        assert!(paragraphs("").is_empty());
        assert!(paragraphs(" \n\n").is_empty());
    }

    #[test]
    fn the_pages_own_words_are_plain_english() {
        for words in [CANNOT_LOAD, NO_STREAMS, SAMPLE, ABOUT_VIDEO] {
            assert!(!words.contains("n't"), "{words}");
        }
    }
}
