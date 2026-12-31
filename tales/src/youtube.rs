//! Reading the Live page's livestreams, playlists and Shorts from YouTube's
//! Data API, and turning YouTube's answers into what the page shows
//! (core/src/live.rs).
//!
//! The channel is named by its handle, YOUTUBE_CHANNEL in the server's .env,
//! so it can change without a new build of anything: the service looks the
//! handle up each time it starts. The key, YOUTUBE_API_KEY, goes to YouTube
//! in a header, never in an address, and never to the page.
//!
//! YouTube allows 10,000 units of requests a day, and every request here
//! costs one. Its search costs far more and has a small allowance of its
//! own, so nothing here searches: the newest uploads are listed, then looked
//! up, and the stream that leads the page is chosen from those (`choose`).
//!
//! Only the channel's own videos are shown. A public playlist can hold
//! anyone's videos, such as a playlist of favourite songs, and the site
//! shouldn't play other people's work, so a playlist is only passed on when
//! every video in it was uploaded by the channel (`its_own_videos`), and it's
//! passed on with those videos, for the page to list and play.
//!
//! A livestream can be put in a playlist as soon as it's scheduled. Until
//! it's over there's nothing in it to watch there, so it stays out of the
//! playlists and only leads the page (`not_over`, `over_only`).
//!
//! Until both settings are there, the page gets `sample`: made-up content,
//! so the page's layout can be seen before the channel is connected.

use crate::live::{self, Channel, Live, Playlist, PlaylistVideo, State, Stream, Video};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::time::Duration;

/// YouTube's Data API.
pub const API: &str = "https://www.googleapis.com/youtube/v3";

/// The longest the service waits for one answer from YouTube.
const WAIT: Duration = Duration::from_secs(10);
/// The most it reads of one answer from YouTube.
const MOST_JSON: u64 = 4 * 1024 * 1024;
/// YouTube gives at most 50 of anything at a time.
const AT_ONCE: &str = "50";
/// Playlists are read 50 at a time, up to 500.
const MOST_PLAYLIST_PAGES: usize = 10;
/// A playlist's videos are checked 50 at a time, up to 500. A longer
/// playlist can't be checked to its end, so it's left out.
const MOST_VIDEO_PAGES: usize = 10;
/// How many Shorts the page shows.
const SHORTS: usize = 12;
/// A stream still marked as coming this long after it should have started
/// was never held, so it doesn't lead the page.
const MISSED_AFTER: i64 = 12 * 60 * 60;

/// YouTube's Data API, for one channel.
pub struct YouTube {
    /// Where the API is, with no / at the end.
    url: String,
    key: String,
    /// The channel's handle, with its @.
    handle: String,
    agent: ureq::Agent,
}

/// The channel, once its handle has been looked up.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub channel: Channel,
    /// The playlist YouTube keeps of everything the channel has uploaded,
    /// newest first: its livestreams are in it.
    pub uploads: String,
}

/// The channel's livestreams, among its newest uploads.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Streams {
    /// The stream that leads the Live page: see `choose`.
    pub leads: Option<Stream>,
    /// The videos that are live now, or scheduled and not yet started.
    pub not_over: Vec<String>,
}

/// A list from YouTube.
#[derive(Debug, Deserialize)]
struct List<T> {
    #[serde(default = "Vec::new")]
    items: Vec<T>,
    #[serde(default, rename = "nextPageToken")]
    next: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Snippet {
    #[serde(default)]
    title: String,
    /// What the video's description says, as plain text.
    #[serde(default)]
    description: String,
    #[serde(default)]
    thumbnails: Thumbnails,
    /// "live", "upcoming" or "none".
    #[serde(default, rename = "liveBroadcastContent")]
    broadcast: String,
    /// On an entry in a playlist: the video it is.
    #[serde(default, rename = "resourceId")]
    resource: Resource,
    /// On an entry in a playlist: the channel that uploaded the video.
    /// YouTube leaves it out for a video that's private or deleted.
    #[serde(default, rename = "videoOwnerChannelId")]
    owner: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Resource {
    #[serde(default, rename = "videoId")]
    video: String,
}

/// A picture at each size YouTube made it.
#[derive(Debug, Default, Deserialize)]
struct Thumbnails {
    maxres: Option<Thumbnail>,
    standard: Option<Thumbnail>,
    high: Option<Thumbnail>,
    medium: Option<Thumbnail>,
}

#[derive(Debug, Deserialize)]
struct Thumbnail {
    #[serde(default)]
    url: String,
}

impl Thumbnails {
    /// The largest picture there is, if it's on YouTube's own picture
    /// servers: the page loads nothing from anywhere else.
    fn best(self) -> Option<String> {
        [self.maxres, self.standard, self.high, self.medium]
            .into_iter()
            .flatten()
            .map(|thumbnail| thumbnail.url)
            .find(|url| {
                url.strip_prefix("https://")
                    .and_then(|rest| rest.split('/').next())
                    .is_some_and(|host| host == "i.ytimg.com" || host.ends_with(".ytimg.com"))
            })
    }
}

#[derive(Debug, Deserialize)]
struct ChannelItem {
    id: String,
    #[serde(default)]
    snippet: Snippet,
    #[serde(default, rename = "contentDetails")]
    details: ChannelDetails,
}

#[derive(Debug, Default, Deserialize)]
struct ChannelDetails {
    #[serde(default, rename = "relatedPlaylists")]
    related: Related,
}

#[derive(Debug, Default, Deserialize)]
struct Related {
    #[serde(default)]
    uploads: String,
}

#[derive(Debug, Deserialize)]
struct Entry {
    #[serde(default)]
    snippet: Snippet,
}

/// A video as YouTube describes it: only what the service uses.
#[derive(Debug, Default, Deserialize)]
pub struct Item {
    id: String,
    #[serde(default)]
    snippet: Snippet,
    /// Only on videos that are, or were, livestreams.
    #[serde(default, rename = "liveStreamingDetails")]
    streaming: Option<Streaming>,
}

#[derive(Debug, Default, Deserialize)]
struct Streaming {
    #[serde(default, rename = "scheduledStartTime")]
    scheduled: Option<String>,
    #[serde(default, rename = "actualStartTime")]
    started: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlaylistItem {
    id: String,
    #[serde(default)]
    snippet: Snippet,
    #[serde(default, rename = "contentDetails")]
    details: PlaylistDetails,
}

#[derive(Debug, Default, Deserialize)]
struct PlaylistDetails {
    #[serde(default, rename = "itemCount")]
    count: u32,
}

impl YouTube {
    /// `url` is `API`, except in the tests. `handle` must be one
    /// (live::is_handle).
    pub fn new(url: &str, key: &str, handle: &str) -> YouTube {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(WAIT))
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent("ffxiv-shop shop-tales")
            .build()
            .into();
        YouTube {
            url: url.trim_end_matches('/').to_string(),
            key: key.to_string(),
            handle: handle.to_string(),
            agent,
        }
    }

    /// `problem`, without the key, should it ever be part of it.
    fn unseen(&self, problem: String) -> String {
        if self.key.is_empty() {
            problem
        } else {
            problem.replace(&self.key, "(key)")
        }
    }

    /// Reads a list from the API: None when YouTube says there's nothing
    /// there.
    fn read<T: DeserializeOwned>(
        &self,
        list: &str,
        query: &[(&str, &str)],
    ) -> Result<Option<List<T>>, String> {
        let mut request = self
            .agent
            .get(format!("{}/{list}", self.url))
            .header("X-Goog-Api-Key", &self.key);
        for (name, value) in query {
            request = request.query(*name, *value);
        }
        let mut response = request
            .call()
            .map_err(|e| self.unseen(format!("YouTube could not be reached ({e})")))?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(MOST_JSON)
            .read_to_vec()
            .map_err(|e| self.unseen(format!("YouTube's answer could not be read ({e})")))?;
        match status {
            200 => serde_json::from_slice(&body)
                .map(Some)
                .map_err(|e| format!("YouTube's answer could not be read ({e})")),
            404 => Ok(None),
            // A key that's wrong, not allowed to use this API, or out of
            // requests for the day. YouTube says which.
            400 | 401 | 403 => Err(format!(
                "YouTube turned the request down ({status}{}): check YOUTUBE_API_KEY",
                reason(&body)
                    .map(|reason| format!(", {reason}"))
                    .unwrap_or_default()
            )),
            status => Err(format!("YouTube answered {status}")),
        }
    }

    /// Looks the channel's handle up.
    pub fn channel(&self) -> Result<Found, String> {
        let answer: Option<List<ChannelItem>> = self.read(
            "channels",
            &[
                ("part", "snippet,contentDetails"),
                ("forHandle", &self.handle),
            ],
        )?;
        let no_channel = || {
            format!(
                "YouTube has no channel called {}: check YOUTUBE_CHANNEL",
                self.handle
            )
        };
        let item = answer
            .and_then(|list| list.items.into_iter().next())
            .ok_or_else(no_channel)?;
        if !live::is_id(&item.id) || !live::is_id(&item.details.related.uploads) {
            return Err(no_channel());
        }
        Ok(Found {
            channel: Channel {
                id: item.id,
                name: item.snippet.title,
                handle: self.handle.clone(),
            },
            uploads: item.details.related.uploads,
        })
    }

    /// The channel's livestreams among its 50 newest uploads: the one that
    /// leads the page (see `choose`), and the ones that aren't over yet
    /// (`not_over`). `now` is the time, in seconds since 1970.
    pub fn streams(&self, uploads: &str, now: i64) -> Result<Streams, String> {
        let newest: Option<List<Entry>> = self.read(
            "playlistItems",
            &[
                ("part", "snippet"),
                ("playlistId", uploads),
                ("maxResults", AT_ONCE),
            ],
        )?;
        let ids: Vec<String> = newest
            .map(|list| list.items)
            .unwrap_or_default()
            .into_iter()
            .map(|entry| entry.snippet.resource.video)
            .filter(|id| live::is_id(id))
            .collect();
        if ids.is_empty() {
            return Ok(Streams::default());
        }
        let videos: Option<List<Item>> = self.read(
            "videos",
            &[
                ("part", "snippet,liveStreamingDetails"),
                ("id", &ids.join(",")),
                ("maxResults", AT_ONCE),
            ],
        )?;
        let mut videos = videos.map(|list| list.items).unwrap_or_default();
        // YouTube answers in its own order: back to newest first.
        videos.sort_by_key(|video| ids.iter().position(|id| *id == video.id));
        Ok(Streams {
            not_over: not_over(&videos),
            leads: choose(videos, now),
        })
    }

    /// A playlist's videos, in the playlist's own order, when every one of
    /// them was uploaded by `channel`, so the site only plays the channel's
    /// own videos. Videos that are private or deleted are left out and don't
    /// count either way, as nobody can play them. None for a playlist with
    /// anyone else's video in it, with nothing of the channel's own to
    /// play, or too long to read to its end.
    fn its_own_videos(
        &self,
        playlist: &str,
        channel: &str,
    ) -> Result<Option<Vec<PlaylistVideo>>, String> {
        let mut own = Vec::new();
        let mut next: Option<String> = None;
        for _ in 0..MOST_VIDEO_PAGES {
            let mut query = vec![
                ("part", "snippet"),
                ("playlistId", playlist),
                ("maxResults", AT_ONCE),
            ];
            if let Some(token) = &next {
                query.push(("pageToken", token));
            }
            let Some(list) = self.read::<Entry>("playlistItems", &query)? else {
                return Ok(None);
            };
            for entry in list.items {
                let Snippet {
                    title,
                    description,
                    thumbnails,
                    resource,
                    owner,
                    ..
                } = entry.snippet;
                match owner {
                    Some(owner) if owner == channel => {
                        if live::is_id(&resource.video) {
                            own.push(PlaylistVideo {
                                video: Video {
                                    id: resource.video,
                                    title,
                                    picture: thumbnails.best(),
                                },
                                description,
                            });
                        }
                    }
                    Some(_) => return Ok(None),
                    None => {}
                }
            }
            next = list.next;
            if next.is_none() {
                return Ok((!own.is_empty()).then_some(own));
            }
        }
        Ok(None)
    }

    /// Every public playlist of the channel's own videos, newest first.
    /// (With a key alone, YouTube only lists the public ones.) A playlist
    /// with anyone else's video in it is left out, and the rest come with
    /// their videos: see `its_own_videos`.
    pub fn playlists(&self, channel: &str) -> Result<Vec<Playlist>, String> {
        let mut playlists = Vec::new();
        let mut next: Option<String> = None;
        for _ in 0..MOST_PLAYLIST_PAGES {
            let mut query = vec![
                ("part", "snippet,contentDetails"),
                ("channelId", channel),
                ("maxResults", AT_ONCE),
            ];
            if let Some(token) = &next {
                query.push(("pageToken", token));
            }
            let Some(list) = self.read::<PlaylistItem>("playlists", &query)? else {
                break;
            };
            playlists.extend(
                list.items
                    .into_iter()
                    .filter(|item| live::is_id(&item.id) && item.details.count > 0)
                    .map(|item| Playlist {
                        id: item.id,
                        title: item.snippet.title,
                        picture: item.snippet.thumbnails.best(),
                        videos: item.details.count,
                        entries: Vec::new(),
                    }),
            );
            next = list.next;
            if next.is_none() {
                break;
            }
        }
        let mut own = Vec::with_capacity(playlists.len());
        for playlist in playlists {
            if let Some(entries) = self.its_own_videos(&playlist.id, channel)? {
                own.push(Playlist {
                    // YouTube's own count can include videos that are
                    // private or deleted. The page says how many can be
                    // played.
                    videos: u32::try_from(entries.len()).unwrap_or(u32::MAX),
                    entries,
                    ..playlist
                });
            }
        }
        Ok(own)
    }

    /// The channel's newest Shorts. YouTube keeps a playlist of each
    /// channel's Shorts, named after the channel's ID with "UUSH" for its
    /// "UC". It isn't in YouTube's documentation, so a channel without one
    /// (or the day YouTube stops keeping them) just shows no Shorts.
    pub fn shorts(&self, channel: &str) -> Result<Vec<Video>, String> {
        let Some(rest) = channel.strip_prefix("UC") else {
            return Ok(Vec::new());
        };
        let entries: Option<List<Entry>> = self.read(
            "playlistItems",
            &[
                ("part", "snippet"),
                ("playlistId", &format!("UUSH{rest}")),
                ("maxResults", &SHORTS.to_string()),
            ],
        )?;
        Ok(entries
            .map(|list| list.items)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|entry| {
                let Snippet {
                    title,
                    thumbnails,
                    resource,
                    ..
                } = entry.snippet;
                // A video since made private or deleted has no picture.
                let picture = thumbnails.best()?;
                live::is_id(&resource.video).then_some(Video {
                    id: resource.video,
                    title,
                    picture: Some(picture),
                })
            })
            .collect())
    }
}

/// Why YouTube turned a request down, in its own word, such as
/// "quotaExceeded".
fn reason(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Answer {
        error: Problem,
    }
    #[derive(Deserialize)]
    struct Problem {
        #[serde(default)]
        errors: Vec<Detail>,
    }
    #[derive(Deserialize)]
    struct Detail {
        #[serde(default)]
        reason: String,
    }
    let answer: Answer = serde_json::from_slice(body).ok()?;
    answer
        .error
        .errors
        .into_iter()
        .map(|detail| detail.reason)
        .find(|reason| {
            !reason.is_empty()
                && reason.len() <= 64
                && reason.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

/// Which of `videos` are livestreams that are on air or still to come.
pub fn not_over(videos: &[Item]) -> Vec<String> {
    videos
        .iter()
        .filter(|video| video.streaming.is_some())
        .filter(|video| matches!(video.snippet.broadcast.as_str(), "live" | "upcoming"))
        .map(|video| video.id.clone())
        .collect()
}

/// The playlists as the page is sent them: without the streams that aren't
/// over yet, which only lead the page until they are. Each playlist's count
/// follows, and one left with nothing to list isn't shown until then.
pub fn over_only(playlists: &[Playlist], not_over: &[String]) -> Vec<Playlist> {
    playlists
        .iter()
        .filter_map(|playlist| {
            let entries: Vec<PlaylistVideo> = playlist
                .entries
                .iter()
                .filter(|entry| !not_over.contains(&entry.video.id))
                .cloned()
                .collect();
            (!entries.is_empty()).then(|| Playlist {
                id: playlist.id.clone(),
                title: playlist.title.clone(),
                picture: playlist.picture.clone(),
                videos: u32::try_from(entries.len()).unwrap_or(u32::MAX),
                entries,
            })
        })
        .collect()
}

/// The stream that leads the page, from the channel's uploads, newest first:
/// the one that's live now; or else the next one scheduled; or else the
/// newest one that has ended. None when none of them was a livestream.
pub fn choose(videos: Vec<Item>, now: i64) -> Option<Stream> {
    let mut streams: Vec<Stream> = videos
        .into_iter()
        .filter_map(|video| {
            let streaming = video.streaming?;
            let state = match video.snippet.broadcast.as_str() {
                "live" => State::Live,
                "upcoming" => State::Upcoming,
                _ => State::Ended,
            };
            let starts = match state {
                State::Upcoming => streaming.scheduled,
                State::Live | State::Ended => streaming.started.or(streaming.scheduled),
            };
            Some(Stream {
                video: Video {
                    id: video.id,
                    title: video.snippet.title,
                    picture: video.snippet.thumbnails.best(),
                },
                state,
                starts,
            })
        })
        .collect();
    if let Some(at) = streams
        .iter()
        .position(|stream| stream.state == State::Live)
    {
        return Some(streams.swap_remove(at));
    }
    let next = streams
        .iter()
        .enumerate()
        .filter(|(_, stream)| stream.state == State::Upcoming)
        .filter_map(|(at, stream)| Some((at, seconds(stream.starts.as_deref()?)?)))
        .filter(|(_, starts)| now - starts < MISSED_AFTER)
        .min_by_key(|(_, starts)| *starts)
        .map(|(at, _)| at);
    if let Some(at) = next {
        return Some(streams.swap_remove(at));
    }
    streams
        .into_iter()
        .find(|stream| stream.state == State::Ended)
}

/// A time from YouTube, such as "2026-12-12T19:00:00Z", in seconds since
/// 1970. YouTube's times are in UTC; parts of a second are left out.
pub fn seconds(time: &str) -> Option<i64> {
    let number = |range: std::ops::Range<usize>| -> Option<i64> {
        let digits = time.get(range)?;
        digits
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| digits.parse().ok())
            .flatten()
    };
    let punctuation = time.as_bytes();
    let rest = time.get(19..)?;
    let in_utc = rest == "Z" || (rest.starts_with('.') && rest.ends_with('Z'));
    if punctuation.len() < 20
        || punctuation[4] != b'-'
        || punctuation[7] != b'-'
        || punctuation[10] != b'T'
        || punctuation[13] != b':'
        || punctuation[16] != b':'
        || !in_utc
    {
        return None;
    }
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    // Days since 1970, counting years from March so the leap day comes last.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// `seconds` the other way: the time as YouTube writes it.
fn written(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        of_day / 3_600,
        of_day % 3_600 / 60,
        of_day % 60
    )
}

/// What a sample video's description says, and the paragraph after it on
/// the first video of each sample playlist.
const SAMPLE_ABOUT: &str = "Sample description: what this video is about.";
const SAMPLE_MORE: &str = "A second paragraph, with more to read.";

/// Made-up content for the Live page, until the service has a key and a
/// channel: a stream two days from `now` at seven in the evening (UTC), four
/// playlists with their videos, and six Shorts. Its IDs are empty, so the
/// page shows it without anything to play or to follow to YouTube.
pub fn sample(now: i64) -> Live {
    let evening = (now.div_euclid(86_400) + 2) * 86_400 + 19 * 3_600;
    let video = |title: &str| Video {
        id: String::new(),
        title: title.to_string(),
        picture: None,
    };
    // Every other video has a description, the first with a second
    // paragraph, so each way the page shows one can be seen.
    let entry = |number: u32| PlaylistVideo {
        video: video(&format!("Sample video {number}")),
        description: match number {
            1 => format!("{SAMPLE_ABOUT}\n\n{SAMPLE_MORE}"),
            odd if odd % 2 == 1 => SAMPLE_ABOUT.to_string(),
            _ => String::new(),
        },
    };
    let playlist = |title: &str, videos: u32| Playlist {
        id: String::new(),
        title: title.to_string(),
        picture: None,
        videos,
        entries: (1..=videos).map(entry).collect(),
    };
    Live {
        channel: Channel {
            id: String::new(),
            name: "Sample channel".into(),
            handle: String::new(),
        },
        sample: true,
        feature: Some(Stream {
            video: video("Sample stream: the road into Evercold"),
            state: State::Upcoming,
            starts: Some(written(evening)),
        }),
        playlists: vec![
            playlist("Sample playlist: the main story", 24),
            playlist("Sample playlist: crafting evenings", 12),
            playlist("Sample playlist: dungeons with friends", 9),
            playlist("Sample playlist: housing tours", 5),
        ],
        shorts: [
            "Sample Short: a perfect craft",
            "Sample Short: one more pull",
            "Sample Short: sunrise over the sea",
            "Sample Short: the glamour reveal",
            "Sample Short: a very small victory",
            "Sample Short: mind the edge",
        ]
        .into_iter()
        .map(video)
        .collect(),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 12 December 2026, 12:00 UTC.
    pub const NOON: i64 = 1_797_076_800;

    /// A video as the API's `videos` list gives it.
    pub fn video_json(id: &str, broadcast: &str, streaming: &str) -> String {
        let streaming = if streaming.is_empty() {
            String::new()
        } else {
            format!(r#","liveStreamingDetails":{{{streaming}}}"#)
        };
        format!(
            r#"{{"kind":"youtube#video","id":"{id}","snippet":{{"title":"Video {id}","liveBroadcastContent":"{broadcast}","thumbnails":{{"default":{{"url":"https://i.ytimg.com/vi/{id}/default.jpg"}},"high":{{"url":"https://i.ytimg.com/vi/{id}/hqdefault.jpg"}},"maxres":{{"url":"https://i.ytimg.com/vi/{id}/maxresdefault.jpg"}}}}}}{streaming}}}"#
        )
    }

    fn videos(json: &[String]) -> Vec<Item> {
        serde_json::from_str(&format!("[{}]", json.join(","))).unwrap()
    }

    #[test]
    fn times_are_read_and_written() {
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2026-12-12T12:00:00Z"), Some(NOON));
        assert_eq!(seconds("2026-12-12T12:00:00.000Z"), Some(NOON));
        assert_eq!(seconds("2024-02-29T23:59:59Z"), Some(1_709_251_199));
        assert_eq!(seconds("2000-03-01T00:00:00Z"), Some(951_868_800));
        for bad in [
            "",
            "2026-12-12",
            "2026-12-12T12:00:00",
            "2026-12-12T12:00:00+01:00",
            "2026-13-12T12:00:00Z",
            "2026-12-12 12:00:00Z",
            "2026-12-1éT12:00:00Z",
        ] {
            assert_eq!(seconds(bad), None, "{bad}");
        }
        for time in [0, NOON, 1_709_251_199, 951_868_800, 4_102_444_799] {
            assert_eq!(seconds(&written(time)), Some(time), "{}", written(time));
        }
        assert_eq!(written(NOON), "2026-12-12T12:00:00Z");
    }

    #[test]
    fn a_live_stream_leads() {
        let chosen = choose(
            videos(&[
                video_json(
                    "soon",
                    "upcoming",
                    r#""scheduledStartTime":"2026-12-13T19:00:00Z""#,
                ),
                video_json(
                    "onair",
                    "live",
                    r#""scheduledStartTime":"2026-12-12T11:00:00Z","actualStartTime":"2026-12-12T11:02:10Z""#,
                ),
                video_json("upload", "none", ""),
            ]),
            NOON,
        )
        .unwrap();
        assert_eq!(chosen.video.id, "onair");
        assert_eq!(chosen.state, State::Live);
        assert_eq!(chosen.starts.as_deref(), Some("2026-12-12T11:02:10Z"));
        assert_eq!(
            chosen.video.picture.as_deref(),
            Some("https://i.ytimg.com/vi/onair/maxresdefault.jpg")
        );
    }

    #[test]
    fn a_stream_stays_out_of_its_playlists_until_it_is_over() {
        let videos = videos(&[
            video_json(
                "soon",
                "upcoming",
                r#""scheduledStartTime":"2026-12-13T19:00:00Z""#,
            ),
            video_json(
                "onair",
                "live",
                r#""actualStartTime":"2026-12-12T11:02:10Z""#,
            ),
            video_json(
                "ended",
                "none",
                r#""actualStartTime":"2026-12-05T19:01:00Z""#,
            ),
            video_json("upload", "none", ""),
        ]);
        let waiting = not_over(&videos);
        assert_eq!(waiting, ["soon", "onair"]);

        let entry = |id: &str| PlaylistVideo {
            video: Video {
                id: id.to_string(),
                title: id.to_string(),
                picture: None,
            },
            description: String::new(),
        };
        let playlist = |id: &str, ids: &[&str]| Playlist {
            id: id.to_string(),
            title: id.to_string(),
            picture: None,
            videos: ids.len() as u32,
            entries: ids.iter().map(|id| entry(id)).collect(),
        };
        let playlists = [
            playlist("PLmixed", &["upload", "soon", "ended", "onair"]),
            playlist("PLwaiting", &["soon"]),
            playlist("PLover", &["ended"]),
        ];
        let shown = over_only(&playlists, &waiting);
        // The streams still to come and on air are gone, and the count with
        // them. The one that ended stays, in its place.
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0].id, "PLmixed");
        assert_eq!(shown[0].videos, 2);
        let ids: Vec<&str> = shown[0]
            .entries
            .iter()
            .map(|entry| entry.video.id.as_str())
            .collect();
        assert_eq!(ids, ["upload", "ended"]);
        // A playlist with only a stream that isn't over isn't shown.
        assert_eq!(shown[1], playlists[2]);
        // With no stream waiting, every playlist is as it was.
        assert_eq!(over_only(&playlists, &[]), playlists);
    }

    #[test]
    fn then_the_next_one_scheduled() {
        let list = || {
            videos(&[
                video_json(
                    "later",
                    "upcoming",
                    r#""scheduledStartTime":"2026-12-20T19:00:00Z""#,
                ),
                video_json(
                    "sooner",
                    "upcoming",
                    r#""scheduledStartTime":"2026-12-13T19:00:00Z""#,
                ),
                // Scheduled months ago and never held.
                video_json(
                    "missed",
                    "upcoming",
                    r#""scheduledStartTime":"2026-09-01T19:00:00Z""#,
                ),
                video_json(
                    "ended",
                    "none",
                    r#""scheduledStartTime":"2026-12-05T19:00:00Z","actualStartTime":"2026-12-05T19:01:00Z","actualEndTime":"2026-12-05T21:00:00Z""#,
                ),
            ])
        };
        let chosen = choose(list(), NOON).unwrap();
        assert_eq!(chosen.video.id, "sooner");
        assert_eq!(chosen.state, State::Upcoming);
        assert_eq!(chosen.starts.as_deref(), Some("2026-12-13T19:00:00Z"));
        // A stream running a little late still leads, until it has been
        // missed by twelve hours.
        let late = seconds("2026-12-13T20:00:00Z").unwrap();
        assert_eq!(choose(list(), late).unwrap().video.id, "sooner");
        let much_later = seconds("2026-12-14T08:00:00Z").unwrap();
        assert_eq!(choose(list(), much_later).unwrap().video.id, "later");
    }

    #[test]
    fn then_the_newest_one_that_ended() {
        let chosen = choose(
            videos(&[
                video_json("upload", "none", ""),
                video_json(
                    "newest",
                    "none",
                    r#""actualStartTime":"2026-12-05T19:01:00Z","actualEndTime":"2026-12-05T21:00:00Z""#,
                ),
                video_json(
                    "older",
                    "none",
                    r#""actualStartTime":"2026-11-28T19:01:00Z","actualEndTime":"2026-11-28T21:00:00Z""#,
                ),
            ]),
            NOON,
        )
        .unwrap();
        assert_eq!(chosen.video.id, "newest");
        assert_eq!(chosen.state, State::Ended);
        assert_eq!(chosen.starts.as_deref(), Some("2026-12-05T19:01:00Z"));
        // A channel that has never streamed has nothing to lead with.
        assert_eq!(
            choose(videos(&[video_json("upload", "none", "")]), NOON),
            None
        );
        assert_eq!(choose(Vec::new(), NOON), None);
    }

    #[test]
    fn pictures_only_come_from_youtube() {
        let thumbnails = |url: &str| -> Thumbnails {
            serde_json::from_str(&format!(r#"{{"high":{{"url":"{url}"}}}}"#)).unwrap()
        };
        assert_eq!(
            thumbnails("https://i.ytimg.com/vi/abc/hqdefault.jpg")
                .best()
                .as_deref(),
            Some("https://i.ytimg.com/vi/abc/hqdefault.jpg")
        );
        assert!(
            thumbnails("https://i9.ytimg.com/vi/abc/hq.jpg")
                .best()
                .is_some()
        );
        for elsewhere in [
            "http://i.ytimg.com/vi/abc/hqdefault.jpg",
            "https://example.com/i.ytimg.com/x.jpg",
            "https://i.ytimg.com.example.com/x.jpg",
            "https://ytimg.com.example/x.jpg",
            "javascript:alert(1)",
            "",
        ] {
            assert_eq!(thumbnails(elsewhere).best(), None, "{elsewhere}");
        }
    }

    #[test]
    fn the_sample_has_nothing_to_play() {
        let sample = sample(NOON);
        assert!(sample.sample);
        let feature = sample.feature.unwrap();
        assert_eq!(feature.state, State::Upcoming);
        // Two days on, at seven in the evening.
        assert_eq!(feature.starts.as_deref(), Some("2026-12-14T19:00:00Z"));
        assert_eq!(live::player_address(&feature.video.id), None);
        assert_eq!(sample.playlists.len(), 4);
        assert_eq!(sample.shorts.len(), 6);
        assert!(
            sample
                .playlists
                .iter()
                .all(|playlist| live::playlist_address(&playlist.id).is_none())
        );
        assert!(
            sample
                .shorts
                .iter()
                .all(|short| live::watch_address(&short.id).is_none())
        );
        assert_eq!(live::channel_address(&sample.channel), None);
        // Each playlist lists as many videos as it says it holds, and none
        // of them can be played.
        for playlist in &sample.playlists {
            assert_eq!(playlist.entries.len(), playlist.videos as usize);
            assert!(
                playlist
                    .entries
                    .iter()
                    .all(|entry| live::player_address(&entry.video.id).is_none())
            );
        }
        let first = &sample.playlists[0].entries[0];
        assert!(first.description.contains("\n\n"));
        assert!(sample.playlists[0].entries[1].description.is_empty());
    }

    #[test]
    fn youtubes_reasons_are_passed_on_plainly() {
        assert_eq!(
            reason(br#"{"error":{"code":403,"errors":[{"reason":"quotaExceeded","domain":"youtube.quota"}]}}"#)
                .as_deref(),
            Some("quotaExceeded")
        );
        assert_eq!(
            reason(br#"{"error":{"errors":[{"reason":"<b>no</b>"}]}}"#),
            None
        );
        assert_eq!(reason(b"not json"), None);
    }
}
