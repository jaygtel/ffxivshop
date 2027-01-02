//! Tales From Eorzea: Live, the page of livestreams, as the site and the
//! tales service share it: its addresses and words, and what the service
//! reads from YouTube for the page. The Live page (src/pages/live.rs) and the
//! tales service (tales/, which writes it) both use it from shop-core, so
//! they always agree. Keep it free of browser-only code.
//!
//! Everything the page plays comes from YouTube, by the IDs here. The page
//! builds every YouTube address from an ID with the functions below, and
//! only from an ID that passes `is_id`, so nothing the service was sent can
//! point a player or a link anywhere else.

use serde::{Deserialize, Serialize};

/// The page's name: its window title.
pub const NAME: &str = "Tales From Eorzea: Live";

/// The line under the name on the Live page.
pub const ABOUT: &str = "Sigrid Halvorsen's adventures, streamed live from Eorzea.";

/// The Live page.
pub const ADDRESS: &str = "/live";

/// Where the site reads the page's livestreams, playlists and Shorts: the
/// tales service, behind the site's own web server (see deploy/nginx.conf).
pub const API_ADDRESS: &str = "/api/live";

/// What names the open playlist in the Live page's address, after the `?`:
/// `/live?playlist=…`.
pub const PLAYLIST_KEY: &str = "playlist";

/// The browser tab's title on the Live page.
pub fn title(shop_name: &str) -> String {
    format!("{NAME} – {shop_name}")
}

/// Everything the Live page shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Live {
    pub channel: Channel,
    /// Made-up content, sent until the service has a YouTube key and a
    /// channel to read (see .env.example). Nothing in it can be played.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sample: bool,
    /// What leads the page: the stream that's live now, or else the next
    /// one scheduled, or else the newest one that has ended. None when the
    /// channel has never streamed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<Stream>,
    /// Every public playlist of the channel's own videos, newest first. A
    /// playlist with anyone else's video in it is left out.
    #[serde(default)]
    pub playlists: Vec<Playlist>,
    /// The newest Shorts, newest first.
    #[serde(default)]
    pub shorts: Vec<Video>,
}

/// The YouTube channel everything comes from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    /// The channel's ID, which starts "UC".
    pub id: String,
    pub name: String,
    /// The channel's handle, with its @, such as "@yourchannel".
    pub handle: String,
}

/// Where a livestream is in its life.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// On air now.
    Live,
    /// Scheduled, and not yet started.
    Upcoming,
    /// Over: the recording.
    #[default]
    Ended,
}

/// A livestream.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stream {
    #[serde(flatten)]
    pub video: Video,
    pub state: State,
    /// When it starts, or started, as YouTube gives it: in UTC, such as
    /// "2026-12-12T19:00:00Z". The page shows it in the visitor's own time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts: Option<String>,
}

/// A video: a livestream, a Short or a video in a playlist.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Video {
    pub id: String,
    pub title: String,
    /// Where its picture is, on YouTube. None in the sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// A playlist.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    /// Where its picture is, on YouTube. None in the sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// How many videos it holds that can be played: as many as `entries`
    /// lists, from a service that sends them.
    pub videos: u32,
    /// Its videos, in the playlist's own order, for the page to list and
    /// play one after another. Empty from a service older than the list.
    #[serde(default)]
    pub entries: Vec<PlaylistVideo>,
}

/// A video in a playlist.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlaylistVideo {
    #[serde(flatten)]
    pub video: Video,
    /// What the video's description on YouTube says, as plain text. Empty
    /// when it has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Whether `text` could be one of YouTube's IDs, for a channel, a video or a
/// playlist: letters, digits, hyphens and underscores, and not too long.
/// Every address below is only made from one that is.
pub fn is_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Whether `text` could be a channel's handle: an @, then letters, digits,
/// hyphens, underscores and full stops.
pub fn is_handle(text: &str) -> bool {
    text.strip_prefix('@').is_some_and(|name| {
        !name.is_empty()
            && name.len() <= 64
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
    })
}

/// The Live page with a playlist open, on the site itself. Back then closes
/// the playlist, and the address can be shared.
pub fn playlist_page_address(id: &str) -> Option<String> {
    is_id(id).then(|| format!("{ADDRESS}?{PLAYLIST_KEY}={id}"))
}

/// A video's own page on YouTube.
pub fn watch_address(id: &str) -> Option<String> {
    is_id(id).then(|| format!("https://www.youtube.com/watch?v={id}"))
}

/// A playlist's own page on YouTube.
pub fn playlist_address(id: &str) -> Option<String> {
    is_id(id).then(|| format!("https://www.youtube.com/playlist?list={id}"))
}

/// The channel's own page on YouTube.
pub fn channel_address(channel: &Channel) -> Option<String> {
    if is_handle(&channel.handle) {
        Some(format!("https://www.youtube.com/{}", channel.handle))
    } else {
        is_id(&channel.id).then(|| format!("https://www.youtube.com/channel/{}", channel.id))
    }
}

/// YouTube's player for a video, which starts playing as it opens: the page
/// only opens it once the visitor has pressed play. It's YouTube's own
/// player without its cookies, until the visitor plays something.
pub fn player_address(id: &str) -> Option<String> {
    is_id(id).then(|| format!("https://www.youtube-nocookie.com/embed/{id}?autoplay=1&rel=0"))
}

/// Where YouTube's player is. The page sends its messages to the player
/// here and nowhere else, and takes the player's messages only from here.
pub const PLAYER_ORIGIN: &str = "https://www.youtube-nocookie.com";

/// YouTube's player for a list of videos, which plays them in the order
/// given and stops after the last. It's handed the page's own list, so it
/// plays what the page shows and nothing else: a playlist on YouTube can
/// hold videos the page leaves out.
///
/// `site` is the site's own address without a path, such as
/// `https://aetherandallure.com`: the player answers the page's messages
/// about what it is playing, and only a page at that address.
pub fn list_player_address(ids: &[&str], site: &str) -> Option<String> {
    let first = ids.first()?;
    (ids.iter().all(|id| is_id(id)) && is_site(site)).then(|| {
        format!(
            "{PLAYER_ORIGIN}/embed/{first}?playlist={}&enablejsapi=1&origin={}&autoplay=1&rel=0",
            ids.join(","),
            site.replace(':', "%3A").replace('/', "%2F")
        )
    })
}

/// Whether `text` could be a site's address without a path: http or https,
/// then a name or number, and perhaps a port.
fn is_site(text: &str) -> bool {
    text.strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .is_some_and(|host| {
            !host.is_empty()
                && host.len() <= 255
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'))
        })
}

/// What the page says to YouTube's player, once it has loaded, to be told
/// what the player is doing.
pub const PLAYER_LISTEN: &str = r#"{"event":"listening","id":1,"channel":"widget"}"#;

/// What the page says to YouTube's player to have it play the video at
/// `place` in its list, counted from 0.
pub fn player_play_at(place: usize) -> String {
    format!(r#"{{"event":"command","func":"playVideoAt","args":[{place}]}}"#)
}

/// Something YouTube's player told the page, as JSON, with only the parts
/// the page uses. The player says a great deal, most of it about other
/// things: those messages read as this with nothing in it, or don't read.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct PlayerSaid {
    #[serde(default)]
    info: Option<PlayerInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlayerInfo {
    #[serde(default)]
    playlist_index: Option<i64>,
    #[serde(default)]
    video_data: Option<PlayerVideo>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
struct PlayerVideo {
    #[serde(default)]
    video_id: Option<String>,
}

impl PlayerSaid {
    /// The ID of the video the player holds, if it said, and if it's an ID.
    pub fn video(&self) -> Option<&str> {
        let id = self
            .info
            .as_ref()?
            .video_data
            .as_ref()?
            .video_id
            .as_deref()?;
        is_id(id).then_some(id)
    }

    /// Where the player is in its list, counted from 0, if it said.
    pub fn place(&self) -> Option<usize> {
        usize::try_from(self.info.as_ref()?.playlist_index?).ok()
    }
}

/// How a playlist is laid out in the theatre: the player, and the grid of
/// the playlist's videos. The theatre never scrolls, so the grid shows the
/// videos that fit, and the rest are on further panels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PlaylistLayout {
    /// Whether the grid sits in a column beside the player, as it does where
    /// the screen is wide enough to leave one beside a player of the full
    /// height. Otherwise it's under the player.
    pub beside: bool,
    /// How wide the player is, in pixels. It's 16 by 9.
    pub player_width: f64,
    /// Whether the line under the player shows. It doesn't where there's
    /// only room for the player.
    pub line: bool,
    /// Whether, in place of a grid that doesn't fit, there's a row under the
    /// player to step to the video before and the next one.
    pub steps: bool,
    /// Whether there's room under that row to say what's playing: its title
    /// and a little of its description.
    pub about: bool,
    /// Whether the two steps are at the player's sides, not in a row under
    /// it, as on a short screen: a phone held sideways.
    pub sides: bool,
    /// How many videos sit across the grid, and how many rows of them show.
    /// Both are 0 where there's no grid: a playlist of one video, or a
    /// screen too short for anything but the player.
    pub across: usize,
    pub rows: usize,
}

impl PlaylistLayout {
    /// How many videos show at once.
    pub fn on_a_panel(&self) -> usize {
        self.across * self.rows
    }

    /// How many panels `videos` videos fill. One where there's no grid.
    pub fn panels(&self, videos: usize) -> usize {
        match self.on_a_panel() {
            0 => 1,
            each => videos.div_ceil(each).max(1),
        }
    }

    /// How far in from the sides of a space `width` wide the steps sit, in
    /// pixels. The theatre's close button moves in as far, to stay over the
    /// step to the next video. Nothing where there are no steps.
    pub fn inset(&self, width: f64) -> f64 {
        use sizes::*;
        let spare = width - self.player_width;
        let inset = if self.sides {
            // Out towards the edges, but no further from the player than
            // FAR_STEP.
            (spare - 2.0 * (STEPS + FAR_STEP)) / 2.0
        } else if self.steps {
            spare / 2.0
        } else {
            0.0
        };
        inset.max(0.0)
    }
}

/// Where a playlist's parts go in the theatre. Which of these a screen gets
/// goes by its shape and its width (`arrange_playlist`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shape {
    /// The player as wide as the space, the playlist's videos in a row under
    /// it, and under them what's playing, in words: a tablet or a phone held
    /// upright.
    #[default]
    Upright,
    /// The player as wide as the space, and under it two columns: the videos
    /// at the left, and the words at the right. A window taller than it's
    /// wide, and wider than a tablet.
    Tall,
    /// The player at the left with the videos under it, and the words in a
    /// column at its right as tall as the space: a laptop, a desktop, a
    /// tablet on its side.
    Column,
    /// The player at the left, as tall as the space allows, and everything
    /// else in a column at its right: the words in a box, then the videos,
    /// then the steps. A window much wider than it's tall, with more room
    /// around its parts.
    Wide,
    /// Only the player, with a step at each side of it: a phone held
    /// sideways.
    Sideways,
}

/// How a playlist's videos are shown beside what's playing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Videos {
    /// Not at all: there's one video, or no room. The steps still go from
    /// one to the next.
    #[default]
    Hidden,
    /// Their pictures alone, in one row: where there's too little height
    /// for a title under each.
    Pictures,
    /// Cards: a picture with the video's title under it.
    Cards,
}

/// How a playlist is arranged in the theatre: the player, the playlist's
/// videos, and what's playing, in words. The theatre never scrolls, so the
/// videos that show are the ones that fit, and they follow the player
/// through the playlist.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Arrangement {
    /// Where the parts go.
    pub shape: Shape,
    /// How wide the player is, in pixels. It's 16 by 9.
    pub player_width: f64,
    /// How the videos are shown, how many sit across, and how many rows of
    /// them there are. Both numbers are 0 where they're hidden.
    pub videos: Videos,
    pub across: usize,
    pub rows: usize,
    /// Whether the videos are fitted to the height they're given: the rows
    /// share it, and each picture takes what its title leaves. Otherwise
    /// each video is as tall as its picture, 16 by 9, and its title.
    pub fitted: bool,
    /// In the wide arrangement, how tall the box the words are in is: its
    /// own height and as many more whole lines of description as the column
    /// has height left for. It goes by the window alone, so nothing under
    /// the box moves as the video changes.
    pub box_height: f64,
    /// In the wide arrangement, the room kept above and below its parts.
    /// It's more than the room at their sides where the player has given up
    /// width to its column, and so is shorter than the space.
    pub edge: f64,
    /// Whether there are steps to the video before and the next one: there
    /// are wherever there's more than one video.
    pub steps: bool,
    /// Whether the theatre's name, the video's title and the place are at
    /// their biggest: on the widest windows.
    pub big: bool,
}

impl Arrangement {
    /// How many videos show at once.
    pub fn shown(&self) -> usize {
        self.across * self.rows
    }

    /// How far in from the sides of a space `width` wide the arrangement's
    /// parts sit, in pixels: all of the wide arrangement's, and on a short
    /// screen the steps, which are out towards the edges but no further
    /// from the player than FAR_STEP. The theatre moves its close button in
    /// as far, so it stays over the step to the next video.
    pub fn side(&self, width: f64) -> f64 {
        if self.shape == Shape::Sideways && self.steps {
            let spare = width - self.player_width;
            return ((spare - 2.0 * (sizes::STEPS + sizes::FAR_STEP)) / 2.0).max(0.0);
        }
        if self.shape == Shape::Wide {
            sizes::EDGE
        } else {
            0.0
        }
    }

    /// Which of a playlist's videos show while the one at `place` plays,
    /// both counted from 0: the first of them, and the one after the last.
    /// They're taken a group at a time, so the videos only change when the
    /// player leaves the group that shows. Nothing where they're hidden.
    pub fn showing(&self, place: usize, videos: usize) -> (usize, usize) {
        match self.shown() {
            0 => (0, 0),
            each => {
                let first = place.min(videos.saturating_sub(1)) / each * each;
                (first, (first + each).min(videos))
            }
        }
    }
}

/// The sizes `lay_out_playlist` works from, in pixels. They're the Live
/// page's own, set in assets/scss/pages/_live.scss: change them together.
mod sizes {
    /// The room between the parts of the theatre, and between the videos.
    pub const GAP: f64 = 14.0;
    /// The line under the player, where there's no grid.
    pub const LINE: f64 = 34.0;
    /// The grid's heading, and the room beneath it.
    pub const HEADING: f64 = 37.0;
    pub const UNDER_HEADING: f64 = 28.0;
    /// The room over the heading where the grid is under the player. Beside
    /// the player the heading is at the top, level with the player.
    pub const OVER_HEADING: f64 = 40.0;
    /// The diamonds under the grid, which show when there's more than one
    /// panel.
    pub const DIAMONDS: f64 = 44.0;
    /// About how wide a video in the grid is: there are as many across as
    /// come nearest to it, and never fewer than two.
    pub const VIDEO: f64 = 250.0;
    /// A video's title under its picture, two lines of it.
    pub const TITLE: f64 = 52.0;
    /// The narrowest column worth putting beside the player, and the room
    /// between the two.
    pub const COLUMN: f64 = 420.0;
    pub const BESIDE: f64 = 24.0;
    /// At this height and under there's only room for the player: a phone on
    /// its side (media.phone-on-side, less the theatre's own parts).
    pub const SHORT: f64 = 420.0;
    /// The row of steps that stands in for a grid that doesn't fit, as tall
    /// as its round buttons, and the room over it.
    pub const STEPS: f64 = 42.0;
    pub const OVER_STEPS: f64 = 24.0;
    /// On a short screen the steps are at the player's sides: out at the
    /// screen's edges, where the thumbs are when a phone is held sideways,
    /// but never nearer the player than NEAR_STEP nor further than FAR_STEP.
    pub const NEAR_STEP: f64 = 24.0;
    pub const FAR_STEP: f64 = 100.0;
    /// The room left under the player on a short screen, on top of the
    /// theatre's own padding, so the player isn't hard against the bottom.
    pub const FOOT: f64 = 8.0;
    /// What's playing, under the steps: 24px over it, a title of two lines,
    /// its line, 20px, and three lines of description.
    pub const ABOUT: f64 = 160.0;
    /// The player is no narrower than this, which YouTube recommends (480 by
    /// 270), unless the screen is: the grid gives way first.
    pub const PLAYER: f64 = 480.0;

    // What `arrange_playlist` works from besides.

    /// About how wide a video under the player is: there are as many across
    /// as come nearest to it, and never fewer than three.
    pub const UNDER_VIDEO: f64 = 200.0;
    /// A video's title under its picture there, one line of it, with the
    /// card's frame.
    pub const ONE_LINE: f64 = 26.0;
    /// The room between the player and the videos. Upright, the theatre's
    /// own gap is added to it.
    pub const OVER_VIDEOS: f64 = 24.0;
    /// The room over the words, where they're under the player or the
    /// videos, and the least height worth giving them: a title, a few lines
    /// of description, and the steps.
    pub const OVER_WORDS: f64 = 24.0;
    pub const WORDS: f64 = 180.0;
    /// With a column, the player isn't left narrower than this while the
    /// column can give up width, and the column is never narrower than
    /// this.
    pub const COMFORT: f64 = 600.0;
    pub const NARROW_COLUMN: f64 = 320.0;
    /// The least height of the band under the player for a row of cards,
    /// and for a row of pictures alone.
    pub const CARDS: f64 = 131.0;
    pub const PICTURES: f64 = 90.0;
    /// A space taller than it's wide is arranged upright up to this width,
    /// a window of 960px less the theatre's padding. Wider than that, it
    /// has room for two columns under its player.
    pub const TALL: f64 = 924.0;
    /// The wide arrangement has more room around its parts: this much more
    /// at each edge, and this much between the player and the column.
    pub const EDGE: f64 = 24.0;
    pub const WIDE_BESIDE: f64 = 48.0;
    /// In its column, the box the words are in: a title of one line, eight
    /// lines of description and the button under them, at their biggest.
    /// Then what's around the videos: 6px over the box, 35px under it, a
    /// line, and 39px; and under the videos 21px, the line over the steps,
    /// and 12px.
    pub const BOX: f64 = 299.0;
    pub const AROUND_BOX: f64 = 81.0;
    pub const UNDER_VIDEOS: f64 = 34.0;
    /// A line of the description in the box, at its biggest and otherwise:
    /// the box grows by whole lines.
    pub const BOX_LINE_BIG: f64 = 23.2;
    pub const BOX_LINE: f64 = 20.88;
    /// From this width the theatre's name, the video's title and the place
    /// are at their biggest: a window 2000px wide, less the theatre's
    /// padding.
    pub const BIG: f64 = 1964.0;
}

/// Arranges a playlist of `videos` videos in a space `width` by `height`
/// pixels: what the theatre has left under its name.
///
/// On a short screen that's wider than its player (a phone held sideways)
/// there's the player alone, with a step at each side of it.
///
/// Otherwise the screen gets one of these, by its shape and its width.
///
/// A space wider than it's tall gets a column: the words are in a column at
/// the player's right, as tall as the space, and the videos are in the band
/// the player leaves under itself. That's so even where the player would be
/// bigger upright, as in a window that's nearly square: across a wide
/// screen the upright arrangement has its words and its steps spread too
/// far. Only where a column would leave the player too narrow
/// (`sizes::PLAYER`) is a wide space arranged upright.
///
/// A space taller than it's wide, and wider than a tablet (`sizes::TALL`),
/// is tall: the player is as wide as the space, and under it are two
/// columns, the videos at the left and the words at the right. Upright, a
/// space that wide would have its words and its steps spread right across
/// it, under a single row of videos.
///
/// Any other is arranged upright: the player is as wide as the space, under
/// it is one row of the playlist's videos, as cards, and under them what's
/// playing, in words. Where that would leave the words too little height
/// (`sizes::WORDS`) the videos go, and where it still would, the player
/// gives up height.
///
/// A window so wide that a player of nearly its full height still leaves a
/// column (`sizes::COLUMN`) gets the wide arrangement instead: everything
/// but the player is in that column, the words in a box, the videos under
/// it and the steps at its foot, and there's more room around the parts.
/// A window a little too tall for that gets it too, where the column
/// arrangement would have no height under its player for the videos: the
/// player gives up width to leave the column its own, and the arrangement
/// sits in the middle of the height. The box takes the height the rows of
/// videos leave, a whole line of description at a time. One video has no
/// use for the wide arrangement, and gets the column.
///
/// The videos never take more room than there are videos to fill it. A row
/// has no more across than there are videos, where cards that wide still
/// fit, and there are no more rows than the videos fill.
pub fn arrange_playlist(width: f64, height: f64, videos: usize) -> Arrangement {
    use sizes::*;
    if width <= 0.0 || height <= 0.0 {
        return Arrangement::default();
    }
    let wide = |height: f64| (height * 16.0 / 9.0).max(0.0);
    let tall = |width: f64| width * 9.0 / 16.0;
    let steps = videos > 1;

    // A short screen: the player, FOOT short of the height so it's clear of
    // the bottom, and a step at each side of it when there's more than one
    // video. They take their room from its width where there's none to spare.
    if height <= SHORT && wide(height) <= width {
        let at_sides = if steps {
            2.0 * (STEPS + NEAR_STEP)
        } else {
            0.0
        };
        return Arrangement {
            shape: Shape::Sideways,
            player_width: wide(height - FOOT).min(width - at_sides),
            steps,
            ..Arrangement::default()
        };
    }
    // In a row so wide: how many videos fit across, and how tall each is
    // with so many across, its picture 16 by 9 over one line of title.
    let fit = |row: f64| (((row + GAP) / (UNDER_VIDEO + GAP)).round() as usize).max(3);
    let card = |row: f64, across: usize| {
        tall((row - GAP * (across as f64 - 1.0)) / across as f64) + ONE_LINE
    };

    // With a column: the player beside the narrowest column there can be.
    // That's COLUMN, unless it leaves the player under COMFORT, when the
    // column gives up width, as far as NARROW_COLUMN, to bring it up. The
    // videos are in the band under the player, in rows as wide as it is.
    let beside = {
        let player = width - BESIDE - COLUMN;
        let player = if player >= COMFORT {
            player
        } else {
            COMFORT.min(width - BESIDE - NARROW_COLUMN)
        };
        player.min(wide(height))
    };
    let column_fits = width > height && beside >= PLAYER;
    let band = height - tall(beside) - OVER_VIDEOS;

    // Wide: the player as tall as the space, less the room at the edges,
    // where that leaves a column beside it with room for a row of videos
    // between the box and the steps. Where it would leave the column under
    // COLUMN, and the column arrangement has no height for the videos, the
    // player gives up width to leave the column that much. The videos are
    // two across, each with two lines of title, in as many rows as fit.
    // What the rows leave goes to the box, a whole line at a time.
    if steps {
        let shared = width - 2.0 * EDGE - WIDE_BESIDE;
        let full = wide(height - 2.0 * EDGE);
        let gives_way = column_fits && band < PICTURES && shared - full < COLUMN;
        let (player_width, column) = if gives_way {
            (shared - COLUMN, COLUMN)
        } else {
            (full, shared - full)
        };
        let inside = tall(player_width);
        let each = tall((column - GAP) / 2.0) + TITLE;
        let room = inside - BOX - AROUND_BOX - UNDER_VIDEOS - STEPS;
        let rows = ((room + GAP) / (each + GAP)).floor();
        if column >= COLUMN && rows >= 1.0 {
            let big = width >= BIG;
            let line = if big { BOX_LINE_BIG } else { BOX_LINE };
            let left = room - rows * each - (rows - 1.0) * GAP;
            return Arrangement {
                shape: Shape::Wide,
                player_width,
                videos: Videos::Cards,
                across: 2,
                rows: rows as usize,
                fitted: false,
                box_height: BOX + (left / line).floor() * line,
                edge: (height - inside) / 2.0,
                steps,
                big,
            };
        }
    }

    // The videos in a band so tall, in rows so wide: what the player leaves
    // them. Nothing where the band is too low for their pictures. Their
    // pictures alone, fitted to the band, where it's too low for a title
    // under each. Otherwise cards: no more across than there are videos,
    // where cards that wide still fit the band; as many rows as come
    // nearest to filling it, and no more than the videos fill. The cards
    // are their own height unless that's more than the band has, when
    // they're fitted to it.
    let banded = |row: f64, band: f64| {
        if !steps || band < PICTURES {
            return (Videos::Hidden, 0, 0, false);
        }
        if band < CARDS {
            return (Videos::Pictures, fit(row), 1, true);
        }
        let mut across = fit(row);
        if videos < across && card(row, videos) <= band {
            across = videos;
        }
        let each = card(row, across);
        let rows = (((band + GAP) / (each + GAP)).round() as usize)
            .max(1)
            .min(videos.div_ceil(across));
        let fitted = rows as f64 * each + GAP * (rows as f64 - 1.0) > band + 1.0;
        (Videos::Cards, across, rows, fitted)
    };

    // The column: the videos are in the band under the player, in rows as
    // wide as it is.
    if column_fits {
        let (kind, across, rows, fitted) = banded(beside, band);
        return Arrangement {
            shape: Shape::Column,
            player_width: beside,
            videos: kind,
            across,
            rows,
            fitted,
            steps,
            ..Arrangement::default()
        };
    }

    // Tall: the player as wide as the space. Under it the words have a
    // column of their own (COLUMN) at the right, and the videos have the
    // rest, in the band the player leaves.
    if width <= height && width > TALL {
        let band = height - tall(width) - OVER_VIDEOS;
        let (kind, across, rows, fitted) = banded(width - BESIDE - COLUMN, band);
        return Arrangement {
            shape: Shape::Tall,
            player_width: width,
            videos: kind,
            across,
            rows,
            fitted,
            steps,
            ..Arrangement::default()
        };
    }

    // Upright: the player, a row of videos, the words. The row has no more
    // across than there are videos, where cards that wide still leave the
    // words their height: where they don't, it has as many as fit.
    let taken = tall(width) + GAP + OVER_VIDEOS + OVER_WORDS;
    let left = |across: usize| height - taken - card(width, across);
    let few = fit(width).min(videos).max(1);
    let across = if left(few) >= WORDS { few } else { fit(width) };
    if steps && left(across) >= WORDS {
        return Arrangement {
            shape: Shape::Upright,
            player_width: width,
            videos: Videos::Cards,
            across,
            rows: 1,
            steps,
            ..Arrangement::default()
        };
    }
    Arrangement {
        shape: Shape::Upright,
        player_width: width.min(wide(height - OVER_WORDS - WORDS)),
        steps,
        ..Arrangement::default()
    }
}

/// Whether a description has more than the wide arrangement's box shows,
/// so the box offers the rest. The box shows as much of it as fits, so it
/// has where the whole of it is taller (`whole`) than the room the box has
/// for it (`room`): both in pixels, as the page measured them. Until it has
/// measured, there's nothing more to offer.
pub fn more_to_read(whole: Option<f64>, room: Option<f64>) -> bool {
    matches!((whole, room), (Some(whole), Some(room)) if whole > room + 0.5)
}

/// Lays a playlist of `videos` videos out in a space `width` by `height`
/// pixels: what the theatre has left under its name.
///
/// The player comes first. The grid goes wherever leaves the player bigger:
/// in a column beside it, which a screen wider than it's tall has room for,
/// or in a row under it, as on a tablet or a phone held upright. Beside it,
/// the column is as narrow as it can be (`sizes::COLUMN`) unless a player of
/// the full height leaves more. Under it, more rows show only where the
/// player can't use the height, being as wide as the space already, and
/// there are as many videos across as fit at one size (`sizes::VIDEO`).
///
/// Where neither way leaves the player at least `sizes::PLAYER` wide, or as
/// wide as the screen, there's no grid. A row of steps under the player
/// stands in for it, to go to the video before and the next one, and where
/// the player leaves room under that, what's playing is named and described.
pub fn lay_out_playlist(width: f64, height: f64, videos: usize) -> PlaylistLayout {
    use sizes::*;
    if width <= 0.0 || height <= 0.0 {
        return PlaylistLayout::default();
    }
    let wide = |height: f64| (height * 16.0 / 9.0).max(0.0);
    let across = |width: f64| (((width + GAP) / (VIDEO + GAP)).round() as usize).max(2);
    // A video in the grid: its picture, 16 by 9, and its title.
    let tall = |width: f64, across: usize| {
        (width - GAP * (across as f64 - 1.0)) / across as f64 * 9.0 / 16.0 + TITLE
    };
    let rows = |height: f64, each: f64| (((height + GAP) / (each + GAP)).floor() as usize).max(1);

    // A short screen, where the player fills the height: the player, with a
    // step at each side of it when there's more than one video. A narrow
    // screen that's short has room under its player, and isn't one.
    if height <= SHORT && wide(height) <= width {
        let sides = videos > 1;
        let steps = if sides {
            2.0 * (STEPS + NEAR_STEP)
        } else {
            0.0
        };
        return PlaylistLayout {
            player_width: wide(height - FOOT).min(width - steps),
            steps: sides,
            sides,
            ..PlaylistLayout::default()
        };
    }
    // The player and the line under it.
    let alone = PlaylistLayout {
        player_width: width.min(wide(height - GAP - LINE)),
        line: true,
        ..PlaylistLayout::default()
    };
    if videos <= 1 {
        return alone;
    }
    // The player and the steps, where a grid doesn't fit, and what's playing
    // under them where the player leaves the room.
    let stepped = {
        let player_width = width.min(wide(height - OVER_STEPS - STEPS));
        let left = height - player_width * 9.0 / 16.0 - OVER_STEPS - STEPS;
        PlaylistLayout {
            player_width,
            steps: true,
            about: left >= ABOUT,
            ..PlaylistLayout::default()
        }
    };
    // Beside a player `player_width` wide: the grid in the column that's
    // left, under its heading, with the diamonds under it.
    let beside = |player_width: f64| {
        let column = width - player_width - BESIDE;
        let across = across(column);
        let each = tall(column, across);
        let room = height - HEADING - UNDER_HEADING;
        let all = rows(room, each);
        let rows = if videos > across * all {
            rows(room - DIAMONDS, each)
        } else {
            all
        };
        PlaylistLayout {
            beside: true,
            player_width,
            line: true,
            across,
            rows: rows.min(videos.div_ceil(across)),
            ..PlaylistLayout::default()
        }
    };
    // The biggest player there can be beside the narrowest column.
    let by_column = wide(height).min(width - BESIDE - COLUMN);
    // Under the player: the grid's heading, the grid, the diamonds.
    let across = across(width);
    let each = tall(width, across);
    let rest = OVER_HEADING + HEADING + UNDER_HEADING;
    let diamonds = if videos > across { DIAMONDS } else { 0.0 };
    let player_width = width.min(wide(height - rest - each - diamonds));
    // The player comes first: whichever way leaves it bigger, and no grid
    // where neither leaves it a proper size.
    if by_column >= PLAYER && by_column > player_width {
        return beside(by_column);
    }
    if player_width < PLAYER.min(width) {
        return stepped;
    }
    // What the player can't use goes to more rows.
    let room = height - rest - player_width * 9.0 / 16.0;
    let all = rows(room, each);
    let rows = if videos > across * all {
        rows(room - DIAMONDS, each)
    } else {
        all
    };
    PlaylistLayout {
        beside: false,
        player_width,
        line: true,
        across,
        rows: rows.min(videos.div_ceil(across)),
        ..PlaylistLayout::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live() -> Live {
        Live {
            channel: Channel {
                id: "UCabcdefghijklmnopqrstuv".into(),
                name: "Your Channel".into(),
                handle: "@yourchannel".into(),
            },
            sample: false,
            feature: Some(Stream {
                video: Video {
                    id: "x1Y2z3A4b5C".into(),
                    title: "Into Evercold".into(),
                    picture: Some("https://i.ytimg.com/vi/x1Y2z3A4b5C/maxresdefault.jpg".into()),
                },
                state: State::Upcoming,
                starts: Some("2026-12-12T19:00:00Z".into()),
            }),
            playlists: vec![Playlist {
                id: "PLabc_123-xyz".into(),
                title: "Evercold".into(),
                picture: None,
                videos: 4,
                entries: vec![
                    PlaylistVideo {
                        video: Video {
                            id: "p1Q2r3S4t5U".into(),
                            title: "The first step".into(),
                            picture: None,
                        },
                        description: "Where the road begins.".into(),
                    },
                    PlaylistVideo {
                        video: Video {
                            id: "v6W7x8Y9z0A".into(),
                            title: "The second step".into(),
                            picture: None,
                        },
                        description: String::new(),
                    },
                ],
            }],
            shorts: vec![Video {
                id: "abc123DEF45".into(),
                title: "A short".into(),
                picture: None,
            }],
        }
    }

    /// What the service sends and the page reads, byte for byte. If this
    /// changes, an older page still open in someone's browser reads the new
    /// answer, so only add to it.
    #[test]
    fn the_page_and_the_service_agree() {
        let json = serde_json::to_string(&live()).unwrap();
        assert_eq!(
            json,
            r#"{"channel":{"id":"UCabcdefghijklmnopqrstuv","name":"Your Channel","handle":"@yourchannel"},"feature":{"id":"x1Y2z3A4b5C","title":"Into Evercold","picture":"https://i.ytimg.com/vi/x1Y2z3A4b5C/maxresdefault.jpg","state":"upcoming","starts":"2026-12-12T19:00:00Z"},"playlists":[{"id":"PLabc_123-xyz","title":"Evercold","videos":4,"entries":[{"id":"p1Q2r3S4t5U","title":"The first step","description":"Where the road begins."},{"id":"v6W7x8Y9z0A","title":"The second step"}]}],"shorts":[{"id":"abc123DEF45","title":"A short"}]}"#
        );
        assert_eq!(serde_json::from_str::<Live>(&json).unwrap(), live());
        // The least an answer can hold.
        let least: Live =
            serde_json::from_str(r#"{"channel":{"id":"","name":"","handle":""},"sample":true}"#)
                .unwrap();
        assert!(least.sample);
        assert_eq!(least.feature, None);
        assert!(least.playlists.is_empty() && least.shorts.is_empty());
        // A playlist from a service older than the list of videos.
        let older: Playlist =
            serde_json::from_str(r#"{"id":"PLabc_123-xyz","title":"Evercold","videos":4}"#)
                .unwrap();
        assert!(older.entries.is_empty());
    }

    #[test]
    fn addresses_are_only_made_from_ids() {
        assert_eq!(
            watch_address("x1Y2z3A4b5C").as_deref(),
            Some("https://www.youtube.com/watch?v=x1Y2z3A4b5C")
        );
        assert_eq!(
            playlist_address("PLabc_123-xyz").as_deref(),
            Some("https://www.youtube.com/playlist?list=PLabc_123-xyz")
        );
        assert_eq!(
            playlist_page_address("PLabc_123-xyz").as_deref(),
            Some("/live?playlist=PLabc_123-xyz")
        );
        assert_eq!(
            player_address("x1Y2z3A4b5C").as_deref(),
            Some("https://www.youtube-nocookie.com/embed/x1Y2z3A4b5C?autoplay=1&rel=0")
        );
        for bad in ["", "a b", "x?y=z", "../x", "a/b", "é", &"a".repeat(65)] {
            assert!(!is_id(bad), "{bad}");
            assert_eq!(watch_address(bad), None);
            assert_eq!(playlist_address(bad), None);
            assert_eq!(playlist_page_address(bad), None);
            assert_eq!(player_address(bad), None);
        }
    }

    #[test]
    fn a_list_plays_from_the_pages_own_videos() {
        assert_eq!(
            list_player_address(&["x1Y2z3A4b5C", "d6E7f8G9h0I"], "https://shop.example").as_deref(),
            Some(
                "https://www.youtube-nocookie.com/embed/x1Y2z3A4b5C?playlist=x1Y2z3A4b5C,d6E7f8G9h0I&enablejsapi=1&origin=https%3A%2F%2Fshop.example&autoplay=1&rel=0"
            )
        );
        // On the computer the site is built on, it has a port.
        assert!(
            list_player_address(&["x1Y2z3A4b5C"], "http://127.0.0.1:8080")
                .is_some_and(|address| address.contains("origin=http%3A%2F%2F127.0.0.1%3A8080&"))
        );
        // Nothing to play, an ID that isn't one, or a site that isn't one.
        assert_eq!(list_player_address(&[], "https://shop.example"), None);
        assert_eq!(
            list_player_address(&["x1Y2z3A4b5C", "a b"], "https://shop.example"),
            None
        );
        for bad in [
            "",
            "shop.example",
            "https://",
            "https://shop.example/live",
            "https://a b",
            "ftp://x",
        ] {
            assert_eq!(list_player_address(&["x1Y2z3A4b5C"], bad), None, "{bad}");
        }
    }

    #[test]
    fn what_the_page_says_to_the_player_is_json() {
        let listen: serde_json::Value = serde_json::from_str(PLAYER_LISTEN).unwrap();
        assert_eq!(listen["event"], "listening");
        let play: serde_json::Value = serde_json::from_str(&player_play_at(2)).unwrap();
        assert_eq!(play["func"], "playVideoAt");
        assert_eq!(play["args"][0], 2);
    }

    #[test]
    fn what_the_player_says_is_read() {
        // Of the video it holds and its place in its list.
        let said: PlayerSaid = serde_json::from_str(
            r#"{"event":"infoDelivery","id":1,"channel":"widget","info":{"playerState":1,"playlistIndex":1,"videoData":{"video_id":"d6E7f8G9h0I","author":"Your Channel","title":"A video"},"currentTime":3.2}}"#,
        )
        .unwrap();
        assert_eq!(said.video(), Some("d6E7f8G9h0I"));
        assert_eq!(said.place(), Some(1));

        // It often says only one of them, or neither.
        let said: PlayerSaid =
            serde_json::from_str(r#"{"event":"infoDelivery","info":{"playlistIndex":0}}"#).unwrap();
        assert_eq!((said.video(), said.place()), (None, Some(0)));
        for nothing in [
            r#"{"event":"onReady","info":null}"#,
            r#"{"event":"infoDelivery","info":{"currentTime":4.1}}"#,
            r#"{"event":"infoDelivery","info":{"playlistIndex":-1,"videoData":{"video_id":""}}}"#,
            r#"{"event":"infoDelivery","info":{"videoData":{"video_id":"a b"}}}"#,
            "{}",
        ] {
            let said: PlayerSaid = serde_json::from_str(nothing).unwrap();
            assert_eq!((said.video(), said.place()), (None, None), "{nothing}");
        }
        // What isn't for the page doesn't read at all.
        assert!(
            serde_json::from_str::<PlayerSaid>(r#"{"event":"onStateChange","info":1}"#).is_err()
        );
        assert!(serde_json::from_str::<PlayerSaid>("not json").is_err());
    }

    #[test]
    fn a_playlist_is_laid_out_to_fit_the_screen() {
        // What the theatre has left on each screen, and twelve videos.
        let laid = |width: f64, height: f64| lay_out_playlist(width, height, 12);
        let player = |laid: PlaylistLayout| {
            (
                laid.player_width.round(),
                (laid.player_width * 9.0 / 16.0).round(),
            )
        };

        // A laptop, 1366 by 768, and a desktop, 1920 by 1080: the grid is in
        // a column beside the player, two across, as that leaves the player
        // bigger than a row under it would.
        let laptop = laid(1330.0, 626.0);
        assert_eq!((laptop.beside, laptop.across, laptop.rows), (true, 2, 2));
        assert_eq!(player(laptop), (886.0, 498.0));
        assert_eq!(laptop.panels(12), 3);
        let desktop = laid(1884.0, 938.0);
        assert_eq!((desktop.beside, desktop.across), (true, 2));
        assert_eq!(player(desktop), (1440.0, 810.0));

        // A very wide screen, 2560 by 1267: the player is the full height,
        // and the grid is in a column beside it, two across.
        let wide = laid(2524.0, 1125.0);
        assert_eq!((wide.beside, wide.across), (true, 2));
        assert_eq!(player(wide), (2000.0, 1125.0));
        assert_eq!((wide.rows, wide.on_a_panel(), wide.panels(12)), (5, 10, 2));

        // A tablet, 768 by 1024: three across, and the player the full
        // width. A phone, 390 by 844: two across, in two rows, as the
        // player can't use the height.
        let tablet = laid(732.0, 882.0);
        assert_eq!((tablet.beside, tablet.across), (false, 3));
        assert_eq!(tablet.player_width, 732.0);
        let phone = laid(366.0, 716.0);
        assert_eq!((phone.across, phone.rows, phone.panels(12)), (2, 2, 3));
        assert_eq!(phone.player_width, 366.0);

        // Fewer videos than fit: no more rows than they fill.
        assert_eq!(lay_out_playlist(366.0, 716.0, 2).rows, 1);
        assert_eq!(lay_out_playlist(366.0, 716.0, 2).panels(2), 1);

        // One video: the player and no grid.
        let one = lay_out_playlist(1330.0, 626.0, 1);
        assert_eq!((one.across, one.rows, one.panels(1)), (0, 0, 1));
        assert_eq!(player(one), (1028.0, 578.0));

        // A phone held sideways, 844 by 390: the player, 8px short of the
        // height so it's clear of the bottom, and a step at each side of
        // it. They're out at the screen's edges, under the thumbs, so the
        // close button stays in its corner.
        let short = laid(820.0, 310.0);
        assert_eq!((short.across, short.rows), (0, 0));
        assert_eq!((short.steps, short.sides, short.about), (true, true, false));
        assert_eq!(player(short), (537.0, 302.0));
        assert_eq!(short.inset(820.0), 0.0);
        // Smaller ones, 667 by 375 and 568 by 320: the steps take their
        // room from the player's width.
        assert_eq!(player(laid(643.0, 295.0)), (510.0, 287.0));
        assert_eq!(player(laid(544.0, 240.0)), (412.0, 232.0));
        // A short, wide window, 1400 by 560: the steps stay within 100px of
        // the player, and the close button comes in with them.
        let low = laid(1364.0, 418.0);
        assert_eq!(player(low), (729.0, 410.0));
        assert_eq!(low.inset(1364.0).round(), 176.0);
        // One video on a short screen: nowhere to step to.
        let alone = lay_out_playlist(820.0, 310.0, 1);
        assert_eq!((alone.steps, alone.sides), (false, false));
        assert_eq!(player(alone), (537.0, 302.0));
        assert_eq!(alone.inset(820.0), 0.0);

        // A laptop's window with the browser's own bars, 1366 by 650: the
        // grid is beside the player. A narrower one, 860 by 650: neither
        // way leaves the player a proper size, so there's no grid.
        let window = laid(1330.0, 508.0);
        assert_eq!((window.beside, window.across, window.rows), (true, 2, 2));
        assert_eq!(player(window), (886.0, 498.0));
        // The steps are as far in as the player is, and so the close button.
        assert_eq!(laid(824.0, 508.0).inset(824.0).round(), 19.0);
        assert_eq!(laid(1330.0, 626.0).inset(1330.0), 0.0);
        let narrow = laid(824.0, 508.0);
        assert_eq!((narrow.across, narrow.rows, narrow.line), (0, 0, false));
        assert_eq!((narrow.steps, narrow.about), (true, false));
        assert_eq!(player(narrow), (786.0, 442.0));

        // The smallest phones, 320 by 568: no grid fits either, and the
        // player is as wide as the screen, which leaves room under the steps
        // to say what's playing.
        let smallest = laid(296.0, 424.0);
        assert_eq!(
            (smallest.across, smallest.steps, smallest.about),
            (0, true, true)
        );
        assert_eq!(smallest.player_width, 296.0);

        // A phone a little shorter still, 320 by 540, is narrow, not short:
        // its player leaves room for the steps.
        let shorter = laid(296.0, 396.0);
        assert_eq!((shorter.steps, shorter.player_width), (true, 296.0));

        // The line shows wherever there's more than the player.
        assert!(laptop.line && wide.line && phone.line && one.line);
        assert!(!one.steps && !laptop.steps);
        assert!(!short.line);

        // Before the theatre has been measured.
        assert_eq!(laid(0.0, 0.0), PlaylistLayout::default());
    }

    #[test]
    fn a_playlist_is_arranged_to_fit_the_screen() {
        // What the theatre has left on each screen, and twelve videos.
        let arranged = |width: f64, height: f64| arrange_playlist(width, height, 12);
        let player = |arranged: Arrangement| {
            (
                arranged.player_width.round(),
                (arranged.player_width * 9.0 / 16.0).round(),
            )
        };
        let videos = |arranged: Arrangement| (arranged.videos, arranged.across, arranged.rows);

        // A tablet held upright, 820 by 1180: the player the full width, a
        // row of four cards under it, and the words under them.
        let tablet = arranged(784.0, 1038.0);
        assert_eq!(tablet.shape, Shape::Upright);
        assert_eq!(player(tablet), (784.0, 441.0));
        assert_eq!(videos(tablet), (Videos::Cards, 4, 1));
        assert_eq!(tablet.showing(5, 12), (4, 8));
        // A phone, 390 by 844: the same, three across.
        let phone = arranged(366.0, 710.0);
        assert_eq!(player(phone), (366.0, 206.0));
        assert_eq!(videos(phone), (Videos::Cards, 3, 1));
        // A small phone, 320 by 568: a row of videos would leave the words
        // too little, so there's the player and the words.
        let small = arranged(296.0, 434.0);
        assert_eq!(small.shape, Shape::Upright);
        assert_eq!(small.player_width, 296.0);
        assert_eq!(videos(small), (Videos::Hidden, 0, 0));
        assert!(small.steps);
        // Shorter still, 320 by 480: the player gives up height for them.
        assert_eq!(player(arranged(296.0, 346.0)), (252.0, 142.0));

        // A laptop, 1366 by 768: the words in a column 420px wide, and
        // under the player a band 104px tall, too low for titles, so a row
        // of four pictures fitted to it. A desktop, 1920 by 1080, is the
        // same with seven.
        let laptop = arranged(1330.0, 626.0);
        assert_eq!(laptop.shape, Shape::Column);
        assert_eq!(player(laptop), (886.0, 498.0));
        assert_eq!(videos(laptop), (Videos::Pictures, 4, 1));
        assert!(laptop.fitted);
        let desktop = arranged(1884.0, 938.0);
        assert_eq!(player(desktop), (1440.0, 810.0));
        assert_eq!(videos(desktop), (Videos::Pictures, 7, 1));
        // A tablet on its side, 1180 by 820: the band is 260px, which two
        // rows of three cards come nearest to filling, fitted to it.
        let on_side = arranged(1144.0, 678.0);
        assert_eq!(on_side.shape, Shape::Column);
        assert_eq!(player(on_side), (700.0, 394.0));
        assert_eq!(videos(on_side), (Videos::Cards, 3, 2));
        assert!(on_side.fitted);
        assert_eq!(on_side.showing(7, 12), (6, 12));
        // A window 1024 by 768: a 420px column would leave the player 544px
        // wide, so the column gives up width to bring it to 600.
        let square = arranged(988.0, 626.0);
        assert_eq!(player(square), (600.0, 338.0));
        assert_eq!(videos(square), (Videos::Cards, 3, 2));
        // A low, wide window, 1600 by 700: the player is the full height,
        // so there's no band, and the videos are hidden.
        let low = arranged(1564.0, 558.0);
        assert_eq!(low.shape, Shape::Column);
        assert_eq!(player(low), (992.0, 558.0));
        assert_eq!(videos(low), (Videos::Hidden, 0, 0));
        // A window that's nearly square, 1438 by 1278: the player would be
        // bigger upright, but it's wider than it's tall, so it gets the
        // column. The band under the player is tall: the twelve videos fill
        // three rows of five, at their own height, and twenty fill four.
        let nearly_square = arranged(1402.0, 1136.0);
        assert_eq!(nearly_square.shape, Shape::Column);
        assert_eq!(player(nearly_square), (958.0, 539.0));
        assert_eq!(videos(nearly_square), (Videos::Cards, 5, 3));
        assert!(!nearly_square.fitted);
        assert_eq!(
            videos(arrange_playlist(1402.0, 1136.0, 20)),
            (Videos::Cards, 5, 4)
        );

        // A window taller than it's wide and wider than a tablet, 1166 by
        // 1277: the player the full width, and under it three rows of three
        // cards beside the words. A big tablet held upright, 1024 by 1366,
        // is the same, with four rows.
        let tall = arranged(1130.0, 1135.0);
        assert_eq!(tall.shape, Shape::Tall);
        assert_eq!(player(tall), (1130.0, 636.0));
        assert_eq!(videos(tall), (Videos::Cards, 3, 3));
        let big_tablet = arranged(988.0, 1224.0);
        assert_eq!(big_tablet.shape, Shape::Tall);
        assert_eq!(big_tablet.player_width, 988.0);
        assert_eq!(videos(big_tablet), (Videos::Cards, 3, 4));
        // A smaller tablet, 768 by 1024, is upright.
        assert_eq!(arranged(732.0, 886.0).shape, Shape::Upright);
        // A window wider than it's tall but too narrow for a column, 700 by
        // 600: upright.
        assert_eq!(arranged(664.0, 458.0).shape, Shape::Upright);
        // One video on a laptop: the column, and nothing under the player.
        let alone = arrange_playlist(1330.0, 626.0, 1);
        assert_eq!((alone.shape, alone.steps), (Shape::Column, false));
        assert_eq!(videos(alone), (Videos::Hidden, 0, 0));

        // Three videos take no more room than three need. Upright, and in a
        // band with the height for it, the row is three across, so its cards
        // are wider. In a band that two rows would fill there's one row, at
        // its own height. Pictures alone keep their size.
        let few = |width: f64, height: f64| arrange_playlist(width, height, 3);
        assert_eq!(videos(few(784.0, 1038.0)), (Videos::Cards, 3, 1));
        assert_eq!(videos(few(1402.0, 1136.0)), (Videos::Cards, 3, 1));
        assert_eq!(videos(few(1130.0, 1135.0)), (Videos::Cards, 3, 1));
        let few_on_side = few(1144.0, 678.0);
        assert_eq!(videos(few_on_side), (Videos::Cards, 3, 1));
        assert!(!few_on_side.fitted);
        assert_eq!(videos(few(1330.0, 626.0)), (Videos::Pictures, 4, 1));
        // An upright window with less height, 820 by 972: three that wide
        // would leave the words too little, so the row keeps four across.
        assert_eq!(videos(few(784.0, 830.0)), (Videos::Cards, 4, 1));
        // Two videos on a phone: two across.
        assert_eq!(
            videos(arrange_playlist(366.0, 710.0, 2)),
            (Videos::Cards, 2, 1)
        );

        // A very wide window, 2560 by 1267: the wide arrangement. The
        // player is 48px short of the full height, the column is 513px, and
        // three rows of two cards fit between its box and its steps. They
        // leave under a line of description, so the box is its own height.
        let wide = arranged(2524.0, 1125.0);
        assert_eq!(wide.shape, Shape::Wide);
        assert_eq!(player(wide), (1915.0, 1077.0));
        assert_eq!(videos(wide), (Videos::Cards, 2, 3));
        assert_eq!(wide.showing(6, 12), (6, 12));
        assert!(wide.big && wide.steps);
        assert_eq!(
            (wide.box_height, wide.edge, wide.side(2524.0)),
            (299.0, 24.0, 24.0)
        );
        // The same screen with the browser at its full size, 2560 by 1322:
        // a player that tall would leave the column 416px, and the column
        // arrangement has no height under its player for the videos. So the
        // player gives up 4px of width, the column is 420px, and there's a
        // little more room above and below. Its three rows of smaller cards
        // leave the box six more lines.
        let taller = arranged(2524.0, 1180.0);
        assert_eq!(taller.shape, Shape::Wide);
        assert_eq!(player(taller), (2008.0, 1130.0));
        assert_eq!(videos(taller), (Videos::Cards, 2, 3));
        assert_eq!(taller.edge, 25.25);
        assert!((taller.box_height - (299.0 + 6.0 * 23.2)).abs() < 0.001);
        // Taller again, 2560 by 1440: the column arrangement has the height
        // for a row of pictures under its player, so it's that.
        let tallest = arranged(2524.0, 1298.0);
        assert_eq!(tallest.shape, Shape::Column);
        assert_eq!(videos(tallest).0, Videos::Pictures);
        // A narrower window of the same shape, 1920 by 950: wide, but its
        // name and titles aren't at their biggest, and the lines its box
        // grows by are the smaller ones.
        let narrower = arranged(1884.0, 808.0);
        assert_eq!((narrower.shape, narrower.big), (Shape::Wide, false));
        assert_eq!(videos(narrower), (Videos::Cards, 2, 1));
        assert!((narrower.box_height - (299.0 + 6.0 * 20.88)).abs() < 0.001);
        // A 1920 by 1080 screen with the browser at its full size, about
        // 1920 by 969: the player gives up width there too.
        let full_hd = arranged(1884.0, 827.0);
        assert_eq!((full_hd.shape, full_hd.big), (Shape::Wide, false));
        assert_eq!(player(full_hd), (1368.0, 770.0));
        assert_eq!(videos(full_hd), (Videos::Cards, 2, 1));
        // The low, wide window above has a column beside a full-height
        // player too, but no room in it for a row of videos.
        assert_eq!(low.shape, Shape::Column);
        // One video in the very wide window: the column, as anywhere.
        let only = arrange_playlist(2524.0, 1125.0, 1);
        assert_eq!((only.shape, only.big), (Shape::Column, false));
        assert_eq!(player(only), (2000.0, 1125.0));

        // One video: no videos to show, and nowhere to step to.
        let one = arrange_playlist(366.0, 710.0, 1);
        assert_eq!(videos(one), (Videos::Hidden, 0, 0));
        assert!(!one.steps);
        assert_eq!(one.player_width, 366.0);

        // A phone held sideways, 844 by 390: the player, 8px short of the
        // height so it's clear of the bottom, and a step at each side of
        // it. They're out at the screen's edges, under the thumbs, so the
        // close button stays in its corner.
        let short = arranged(820.0, 310.0);
        assert_eq!(short.shape, Shape::Sideways);
        assert_eq!(player(short), (537.0, 302.0));
        assert_eq!(videos(short), (Videos::Hidden, 0, 0));
        assert!(short.steps);
        assert_eq!(short.side(820.0), 0.0);
        // Smaller ones, 667 by 375 and 568 by 320: the steps take their
        // room from the player's width.
        assert_eq!(player(arranged(643.0, 295.0)), (510.0, 287.0));
        assert_eq!(player(arranged(544.0, 240.0)), (412.0, 232.0));
        // A short, wide window, 1400 by 560: the steps stay within 100px of
        // the player, and the close button comes in with them.
        let squat = arranged(1364.0, 418.0);
        assert_eq!(squat.shape, Shape::Sideways);
        assert_eq!(player(squat), (729.0, 410.0));
        assert_eq!(squat.side(1364.0).round(), 176.0);
        // One video on a short screen: nowhere to step to.
        let lone = arrange_playlist(820.0, 310.0, 1);
        assert_eq!((lone.shape, lone.steps), (Shape::Sideways, false));
        assert_eq!(player(lone), (537.0, 302.0));
        assert_eq!(lone.side(820.0), 0.0);

        // No other screen here is one of the widest, and only the wide
        // arrangement's parts sit in from the theatre's sides.
        assert!(!tablet.big && !phone.big && !short.big && !desktop.big);
        assert_eq!(
            (desktop.side(1884.0), desktop.box_height, desktop.edge),
            (0.0, 0.0, 0.0)
        );
        // Before the theatre has been measured.
        assert_eq!(arranged(0.0, 0.0), Arrangement::default());
    }

    #[test]
    fn the_box_offers_the_rest_of_a_long_description() {
        // A description that fits the room the box has for it: nothing
        // more, however many paragraphs it's in.
        assert!(!more_to_read(Some(139.0), Some(238.0)));
        // One that's taller than its room, by more than the rounding of the
        // browser's whole pixels.
        assert!(more_to_read(Some(325.0), Some(238.0)));
        assert!(!more_to_read(Some(238.0), Some(238.0)));
        // Nothing measured yet, or no description at all.
        assert!(!more_to_read(None, None));
        assert!(!more_to_read(None, Some(238.0)));
        assert!(!more_to_read(Some(325.0), None));
    }

    #[test]
    fn the_videos_that_show_follow_the_player() {
        // Two rows of three, and fourteen videos: six show at a time, and
        // the last group has the two that are left.
        let six = Arrangement {
            videos: Videos::Cards,
            across: 3,
            rows: 2,
            ..Arrangement::default()
        };
        assert_eq!(six.shown(), 6);
        assert_eq!(six.showing(0, 14), (0, 6));
        assert_eq!(six.showing(5, 14), (0, 6));
        assert_eq!(six.showing(6, 14), (6, 12));
        assert_eq!(six.showing(13, 14), (12, 14));
        // A place past the end, which a player mid-change can give.
        assert_eq!(six.showing(20, 14), (12, 14));
        // Fewer videos than fit, and none.
        assert_eq!(six.showing(1, 4), (0, 4));
        assert_eq!(six.showing(0, 0), (0, 0));
        // Hidden: nothing shows.
        let hidden = Arrangement::default();
        assert_eq!((hidden.shown(), hidden.showing(3, 14)), (0, (0, 0)));
    }

    #[test]
    fn the_channel_is_reached_by_its_handle() {
        let mut channel = live().channel;
        assert_eq!(
            channel_address(&channel).as_deref(),
            Some("https://www.youtube.com/@yourchannel")
        );
        channel.handle = "yourchannel".into();
        assert_eq!(
            channel_address(&channel).as_deref(),
            Some("https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv")
        );
        channel.id = String::new();
        assert_eq!(channel_address(&channel), None);
        assert!(is_handle("@your.channel_tv-2"));
        for bad in ["", "@", "yourchannel", "@your channel", "@your/channel"] {
            assert!(!is_handle(bad), "{bad}");
        }
    }

    #[test]
    fn the_title_names_the_page() {
        assert_eq!(
            title("Aether & Allure"),
            "Tales From Eorzea: Live – Aether & Allure"
        );
    }
}
