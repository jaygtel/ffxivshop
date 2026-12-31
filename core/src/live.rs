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

/// YouTube's player for a whole playlist, in the same way.
pub fn playlist_player_address(id: &str) -> Option<String> {
    is_id(id).then(|| {
        format!("https://www.youtube-nocookie.com/embed/videoseries?list={id}&autoplay=1&rel=0")
    })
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
        assert_eq!(
            playlist_player_address("PLabc_123-xyz").as_deref(),
            Some(
                "https://www.youtube-nocookie.com/embed/videoseries?list=PLabc_123-xyz&autoplay=1&rel=0"
            )
        );
        for bad in ["", "a b", "x?y=z", "../x", "a/b", "é", &"a".repeat(65)] {
            assert!(!is_id(bad), "{bad}");
            assert_eq!(watch_address(bad), None);
            assert_eq!(playlist_address(bad), None);
            assert_eq!(playlist_page_address(bad), None);
            assert_eq!(player_address(bad), None);
            assert_eq!(playlist_player_address(bad), None);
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
