//! Reading the tales from Ghost's Content API, and turning Ghost's posts
//! into the cards and tales the site shows (core/src/tales.rs), and what
//! their link previews say.
//!
//! On the server the service reads Ghost inside Docker, at
//! http://aether-allure-ghost:2368, so the Content API key never leaves the
//! server. Ghost is set up for https://cms.aetherandallure.com, and answers
//! a request that didn't come over HTTPS with a redirect there, key and all.
//! So each request says it came over HTTPS, as Traefik's do, and the service
//! never follows Ghost anywhere else.

use crate::clean;
use crate::tales::{self, Author, Card, Neighbour, Picture, Tale};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::time::Duration;

/// The longest the service waits for one answer from Ghost.
const WAIT: Duration = Duration::from_secs(10);
/// The most it reads of one answer from Ghost: its JSON, then a picture.
const MOST_JSON: u64 = 16 * 1024 * 1024;
const MOST_PICTURE: u64 = 32 * 1024 * 1024;
/// Ghost gives at most 100 posts at a time, so the list of every tale is
/// read 100 at a time, up to 10,000 tales.
const AT_ONCE: u32 = 100;
const MOST_PAGES: u32 = 100;

/// Cards to a page. Older tales load a page at a time.
pub const PER_PAGE: u32 = 12;

/// The slug of Ghost's internal tag #spoilers. (Internal tags start with #
/// in Ghost, and their slugs with "hash-".)
pub const SPOILERS: &str = "hash-spoilers";

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Ghost's Content API, and Ghost's pictures.
pub struct Ghost {
    /// Where Ghost is, with no / at the end.
    url: String,
    key: String,
    agent: ureq::Agent,
}

/// An answer from Ghost.
struct Got {
    status: u16,
    kind: String,
    /// Where a redirect goes.
    location: Option<String>,
    body: Vec<u8>,
}

/// A post as Ghost's Content API gives it: only what the service uses.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Post {
    pub slug: String,
    #[serde(default)]
    pub title: Option<String>,
    /// Its address on Ghost's own site: https://cms.aetherandallure.com/<slug>/.
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub html: Option<String>,
    /// The excerpt written for it. (Ghost's `excerpt` is cut from the tale
    /// itself when there isn't one, so it's never used: it could give the
    /// story away.)
    #[serde(default)]
    pub custom_excerpt: Option<String>,
    #[serde(default)]
    pub feature_image: Option<String>,
    #[serde(default)]
    pub feature_image_alt: Option<String>,
    #[serde(default)]
    pub feature_image_caption: Option<String>,
    #[serde(default)]
    pub meta_title: Option<String>,
    #[serde(default)]
    pub meta_description: Option<String>,
    #[serde(default)]
    pub og_image: Option<String>,
    #[serde(default)]
    pub og_title: Option<String>,
    #[serde(default)]
    pub og_description: Option<String>,
    #[serde(default)]
    pub twitter_image: Option<String>,
    #[serde(default)]
    pub twitter_title: Option<String>,
    #[serde(default)]
    pub twitter_description: Option<String>,
    /// In Ghost's time zone, with its offset: "2026-12-01T10:00:00.000+00:00".
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub reading_time: Option<u32>,
    #[serde(default)]
    pub tags: Vec<Tag>,
    #[serde(default)]
    pub authors: Vec<Person>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Tag {
    pub slug: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Person {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub profile_image: Option<String>,
    #[serde(default)]
    pub bio: Option<String>,
    /// Their page on Ghost's own site, which says where Ghost is:
    /// https://cms.aetherandallure.com/author/<slug>/.
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Authors {
    #[serde(default)]
    authors: Vec<Person>,
}

/// A tale in the list of every tale.
#[derive(Debug, Clone, Default, Deserialize)]
struct Listed {
    slug: String,
    #[serde(default)]
    title: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Posts<T> {
    posts: Vec<T>,
    #[serde(default)]
    meta: Meta,
}

#[derive(Debug, Default, Deserialize)]
struct Meta {
    #[serde(default)]
    pagination: Pagination,
}

#[derive(Debug, Default, Deserialize)]
struct Pagination {
    #[serde(default)]
    pages: u32,
}

impl Ghost {
    pub fn new(url: &str, key: &str) -> Ghost {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(WAIT))
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent("ffxiv-shop shop-tales")
            .build()
            .into();
        Ghost {
            url: url.trim_end_matches('/').to_string(),
            key: key.to_string(),
            agent,
        }
    }

    /// Asks Ghost for `path`, with `query`.
    fn get(&self, path: &str, query: &[(&str, &str)], most: u64) -> Result<Got, String> {
        let mut request = self
            .agent
            .get(format!("{}{path}", self.url))
            .header("X-Forwarded-Proto", "https")
            .header("Accept-Version", "v6.0");
        for (name, value) in query {
            request = request.query(*name, *value);
        }
        let mut response = request
            .call()
            .map_err(|e| self.unseen(format!("Ghost could not be reached ({e})")))?;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        let status = response.status().as_u16();
        let kind = header("content-type").unwrap_or_default();
        let location = header("location");
        let body = response
            .body_mut()
            .with_config()
            .limit(most)
            .read_to_vec()
            .map_err(|e| self.unseen(format!("Ghost's answer could not be read ({e})")))?;
        Ok(Got {
            status,
            kind,
            location,
            body,
        })
    }

    /// `problem`, without the key, should it ever be part of it.
    fn unseen(&self, problem: String) -> String {
        if self.key.is_empty() {
            problem
        } else {
            problem.replace(&self.key, "(key)")
        }
    }

    /// Reads `path` under the Content API as JSON: None when Ghost says
    /// there's nothing there.
    fn read<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<Option<T>, String> {
        let mut with_key = vec![("key", self.key.as_str())];
        with_key.extend_from_slice(query);
        let got = self.get(&format!("/ghost/api/content/{path}"), &with_key, MOST_JSON)?;
        match got.status {
            200 => serde_json::from_slice(&got.body)
                .map(Some)
                .map_err(|e| format!("Ghost's answer could not be read ({e})")),
            404 => Ok(None),
            401 | 403 => Err(format!(
                "Ghost turned the key down ({}): check GHOST_CONTENT_API_KEY",
                got.status
            )),
            300..=399 => Err(format!(
                "Ghost answered with a redirect ({}): check GHOST_URL",
                got.status
            )),
            status => Err(format!("Ghost answered {status}")),
        }
    }

    /// Every tale's slug and title, newest first.
    pub fn index(&self) -> Result<Vec<Neighbour>, String> {
        let mut every = Vec::new();
        let at_once = AT_ONCE.to_string();
        for page in 1..=MOST_PAGES {
            let number = page.to_string();
            let answer: Posts<Listed> = self
                .read(
                    "posts/",
                    &[
                        ("fields", "slug,title"),
                        ("limit", &at_once),
                        ("page", &number),
                        ("order", "published_at desc"),
                    ],
                )?
                .ok_or("Ghost has no list of posts there: check GHOST_URL")?;
            let last =
                answer.posts.len() < AT_ONCE as usize || answer.meta.pagination.pages <= page;
            every.extend(answer.posts.into_iter().map(|listed| Neighbour {
                slug: listed.slug,
                title: listed.title.unwrap_or_default(),
            }));
            if last {
                break;
            }
        }
        Ok(every)
    }

    /// A page of posts, newest first, with their tags and authors.
    pub fn page(&self, page: u32) -> Result<Vec<Post>, String> {
        let answer: Posts<Post> = self
            .read(
                "posts/",
                &[
                    ("include", "tags,authors"),
                    ("limit", &PER_PAGE.to_string()),
                    ("page", &page.to_string()),
                    ("order", "published_at desc"),
                ],
            )?
            .ok_or("Ghost has no list of posts there: check GHOST_URL")?;
        Ok(answer.posts)
    }

    /// Who writes the tales, from their Ghost profile: the first author
    /// Ghost lists, as the journal has one. None while Ghost has no author
    /// to give (it only lists authors with a published tale).
    pub fn author(&self) -> Result<Option<Author>, String> {
        let answer: Option<Authors> = self.read("authors/", &[("limit", "1")])?;
        Ok(answer
            .and_then(|answer| answer.authors.into_iter().next())
            .map(|person| {
                let origin = person
                    .url
                    .as_deref()
                    .and_then(clean::origin)
                    .unwrap_or_default();
                // Their picture, with its address on the site, as a tale's
                // pictures have.
                let picture = set(&person.profile_image)
                    .and_then(|src| clean::picture(src, origin))
                    .map(|src| Picture {
                        srcset: clean::widths(&src),
                        src,
                        alt: String::new(),
                    });
                Author {
                    name: person.name.trim().to_string(),
                    picture,
                    bio: set(&person.bio).map(str::to_string),
                }
            }))
    }

    /// The post with this slug, with its tags and authors. None if there's no
    /// such tale. `slug` must be one (tales::is_slug).
    pub fn post(&self, slug: &str) -> Result<Option<Post>, String> {
        let answer: Option<Posts<Post>> = self.read(
            &format!("posts/slug/{slug}/"),
            &[("include", "tags,authors")],
        )?;
        Ok(answer.and_then(|answer| answer.posts.into_iter().next()))
    }

    /// One of Ghost's pictures, from its /content/images/: its type and its
    /// bytes. None if Ghost has no such picture. `path` must be safe to ask
    /// for (clean::is_picture_path).
    pub fn picture(&self, path: &str) -> Result<Option<(String, Vec<u8>)>, String> {
        let mut path = format!("/content/images/{path}");
        // Ghost sends a request for a size it can't make, such as an SVG at
        // 600 pixels wide, to the picture itself: that's followed. Anything
        // else it isn't serving goes to its private-site page instead.
        for _ in 0..3 {
            let got = self.get(&path, &[], MOST_PICTURE)?;
            match got.status {
                200 if got.kind.starts_with("image/") => return Ok(Some((got.kind, got.body))),
                200 | 404 => return Ok(None),
                301 | 302 | 303 | 307 | 308 => {
                    let next = got.location.filter(|location| {
                        location
                            .strip_prefix("/content/images/")
                            .is_some_and(clean::is_picture_path)
                    });
                    match next {
                        Some(next) => path = next,
                        None => return Ok(None),
                    }
                }
                status => return Err(format!("Ghost answered {status} for a picture")),
            }
        }
        Err("Ghost kept sending a picture somewhere else".into())
    }
}

/// What a tale's link previews say: each, the first of Ghost's fields that's
/// set (see "Link previews" in the plan for Tales From Eorzea).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sharing {
    /// The browser tab's title, before " – Tales From Eorzea".
    pub title: String,
    pub description: String,
    pub og_title: String,
    pub og_description: String,
    pub twitter_title: String,
    pub twitter_description: String,
    /// The pictures Facebook's and X's previews show: None for the Tales
    /// card.
    pub og_image: Option<Picture>,
    pub twitter_image: Option<Picture>,
    pub author: Option<String>,
    pub published: String,
    pub modified: Option<String>,
}

/// A tale as the service keeps it: what its page shows, and what its link
/// previews say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Told {
    pub tale: Tale,
    pub sharing: Sharing,
}

/// A field's text, if it's set.
fn set(field: &Option<String>) -> Option<&str> {
    field
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// The day of a date as Ghost gives it, written out: "1 December 2026". It's
/// the day in Ghost's own time zone, which is the UK's.
pub fn written_date(given: &str) -> Option<String> {
    let mut parts = given.get(..10)?.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    let year: u32 = year.parse().ok()?;
    let month = MONTHS.get(month.parse::<usize>().ok()?.checked_sub(1)?)?;
    let day: u32 = day.parse().ok()?;
    (1..=31)
        .contains(&day)
        .then(|| format!("{day} {month} {year}"))
}

/// The line a tale's card and previews show when it has no excerpt, which
/// gives nothing away.
pub fn general_line(author: Option<&str>) -> String {
    match author {
        Some(name) if !name.trim().is_empty() => format!("A tale by {}.", name.trim()),
        _ => format!("A tale from {}.", tales::NAME),
    }
}

impl Post {
    pub fn title(&self) -> &str {
        set(&self.title).unwrap_or_default()
    }

    /// Where Ghost's own pictures and pages are, from the post's address.
    fn origin(&self) -> &str {
        self.url
            .as_deref()
            .and_then(clean::origin)
            .unwrap_or_default()
    }

    pub fn spoilers(&self) -> bool {
        self.tags.iter().any(|tag| tag.slug == SPOILERS)
    }

    fn author(&self) -> Option<&Person> {
        self.authors.first()
    }

    fn summary(&self) -> String {
        set(&self.custom_excerpt)
            .or_else(|| set(&self.og_description))
            .map(str::to_string)
            .unwrap_or_else(|| general_line(self.author().map(|author| author.name.as_str())))
    }

    /// One of the post's pictures, with its address on the site.
    fn picture(&self, src: &Option<String>, alt: &str) -> Option<Picture> {
        let src = clean::picture(set(src)?, self.origin())?;
        Some(Picture {
            srcset: clean::widths(&src),
            src,
            alt: alt.trim().to_string(),
        })
    }

    fn feature(&self) -> Option<Picture> {
        self.picture(
            &self.feature_image,
            set(&self.feature_image_alt).unwrap_or_default(),
        )
    }

    /// A picture chosen for sharing: Facebook's, then X's.
    fn shared_picture(&self) -> Option<Picture> {
        self.picture(&self.og_image, "")
            .or_else(|| self.picture(&self.twitter_image, ""))
    }

    /// The tale's card on the Tales page. A tale with spoilers only shows a
    /// picture chosen for sharing, never its feature picture.
    pub fn card(&self) -> Card {
        let published = self.published_at.clone().unwrap_or_default();
        Card {
            slug: self.slug.clone(),
            title: self.title().to_string(),
            date: written_date(&published).unwrap_or_default(),
            published,
            summary: self.summary(),
            picture: if self.spoilers() {
                self.shared_picture()
            } else {
                self.feature().or_else(|| self.shared_picture())
            },
            minutes: self.reading_time.unwrap_or(0),
            spoilers: self.spoilers(),
        }
    }

    /// The tale, and what its link previews say. Its newer and older tales
    /// come from the list of every tale, when it's asked for.
    pub fn told(&self) -> Told {
        let origin = self.origin();
        let card = self.card();
        let author = self.author().map(|person| Author {
            name: person.name.trim().to_string(),
            picture: self.picture(&person.profile_image, ""),
            bio: set(&person.bio).map(str::to_string),
        });
        let og_title = set(&self.og_title).unwrap_or(self.title()).to_string();
        let og_description = set(&self.og_description)
            .map(str::to_string)
            .unwrap_or_else(|| card.summary.clone());
        // Facebook's picture, then the feature picture; for a tale with
        // spoilers, only one chosen for sharing. Without one, the Tales card.
        let og_image = if self.spoilers() {
            self.shared_picture()
        } else {
            self.picture(&self.og_image, "").or_else(|| self.feature())
        };
        let sharing = Sharing {
            title: set(&self.meta_title).unwrap_or(self.title()).to_string(),
            description: set(&self.meta_description)
                .map(str::to_string)
                .unwrap_or_else(|| card.summary.clone()),
            twitter_title: set(&self.twitter_title).unwrap_or(&og_title).to_string(),
            twitter_description: set(&self.twitter_description)
                .map(str::to_string)
                .unwrap_or_else(|| og_description.clone()),
            og_title,
            og_description,
            twitter_image: self
                .picture(&self.twitter_image, "")
                .or_else(|| og_image.clone()),
            og_image,
            author: author
                .as_ref()
                .map(|author| author.name.clone())
                .filter(|name| !name.is_empty()),
            published: card.published.clone(),
            modified: set(&self.updated_at).map(str::to_string),
        };
        let tale = Tale {
            feature: self.feature(),
            caption: set(&self.feature_image_caption)
                .map(|caption| clean::html(caption, origin))
                .filter(|caption| !caption.trim().is_empty()),
            author,
            html: clean::html(self.html.as_deref().unwrap_or_default(), origin),
            newer: None,
            older: None,
            card,
        };
        Told { tale, sharing }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A post as Ghost's Content API gives it with its tags and authors
    /// (from Ghost's own tests), with Sigrid's details.
    pub fn post_json(slug: &str, title: &str, published: &str) -> String {
        format!(
            r#"{{
              "id": "6750b6a1e4b0a1b2c3d4e5f6",
              "uuid": "0b5c2c1e-4f3a-4b1e-9d6a-3f2b1c0d9e8f",
              "title": "{title}",
              "slug": "{slug}",
              "html": "<p>The snow came early to Evercold.</p><figure class=\"kg-card kg-image-card\"><img src=\"https://cms.aetherandallure.com/content/images/2026/12/gate.jpg\" class=\"kg-image\" alt=\"The gate\" loading=\"lazy\" width=\"1200\" height=\"800\"></figure>",
              "comment_id": "6750b6a1e4b0a1b2c3d4e5f6",
              "feature_image": "https://cms.aetherandallure.com/content/images/2026/12/snow.jpg",
              "featured": false,
              "visibility": "public",
              "created_at": "2026-11-30T21:14:03.000+00:00",
              "updated_at": "2026-12-01T09:58:12.000+00:00",
              "published_at": "{published}",
              "custom_excerpt": null,
              "codeinjection_head": null,
              "codeinjection_foot": null,
              "custom_template": null,
              "canonical_url": null,
              "tags": [
                {{"id": "6750b6a1e4b0a1b2c3d4e5f7", "name": "Evercold", "slug": "evercold", "description": null, "feature_image": null, "visibility": "public", "url": "https://cms.aetherandallure.com/tag/evercold/"}}
              ],
              "authors": [
                {{"id": "1", "name": "Sigrid Halvorsen", "slug": "sigrid", "profile_image": "https://cms.aetherandallure.com/content/images/2026/12/sigrid.png", "cover_image": null, "bio": "A Master Artisan of Sagittarius.", "website": null, "location": null, "url": "https://cms.aetherandallure.com/author/sigrid/"}}
              ],
              "primary_author": {{"id": "1", "name": "Sigrid Halvorsen", "slug": "sigrid"}},
              "primary_tag": {{"id": "6750b6a1e4b0a1b2c3d4e5f7", "name": "Evercold", "slug": "evercold"}},
              "url": "https://cms.aetherandallure.com/{slug}/",
              "excerpt": "The snow came early to Evercold.",
              "reading_time": 4,
              "access": true,
              "comments": false,
              "og_image": null,
              "og_title": null,
              "og_description": null,
              "twitter_image": null,
              "twitter_title": null,
              "twitter_description": null,
              "meta_title": null,
              "meta_description": null,
              "email_subject": null,
              "frontmatter": null,
              "feature_image_alt": "Snow on the road to Evercold",
              "feature_image_caption": "<span style=\"white-space: pre-wrap;\">The first snow</span>"
            }}"#
        )
    }

    fn post() -> Post {
        serde_json::from_str(&post_json(
            "day-one",
            "Day One of Early Access",
            "2026-12-01T10:00:00.000+00:00",
        ))
        .unwrap()
    }

    #[test]
    fn dates_are_written_out() {
        assert_eq!(
            written_date("2026-12-01T10:00:00.000+00:00").as_deref(),
            Some("1 December 2026")
        );
        // Ghost gives the UK's own day, summer time included.
        assert_eq!(
            written_date("2027-07-01T00:30:00.000+01:00").as_deref(),
            Some("1 July 2027")
        );
        assert_eq!(written_date("2026-13-01T10:00:00.000+00:00"), None);
        assert_eq!(written_date("1 December"), None);
        assert_eq!(written_date(""), None);
    }

    #[test]
    fn a_card_shows_the_tale_without_giving_it_away() {
        let card = post().card();
        assert_eq!(card.slug, "day-one");
        assert_eq!(card.title, "Day One of Early Access");
        assert_eq!(card.date, "1 December 2026");
        assert_eq!(card.published, "2026-12-01T10:00:00.000+00:00");
        // Ghost's own excerpt is cut from the tale, so it's never used.
        assert_eq!(card.summary, "A tale by Sigrid Halvorsen.");
        assert_eq!(card.minutes, 4);
        assert!(!card.spoilers);
        let picture = card.picture.unwrap();
        assert_eq!(picture.src, "/tales/images/2026/12/snow.jpg");
        assert_eq!(picture.alt, "Snow on the road to Evercold");
        assert!(
            picture
                .srcset
                .unwrap()
                .starts_with("/tales/images/size/w600/2026/12/snow.jpg 600w, ")
        );
    }

    #[test]
    fn an_excerpt_or_a_card_description_is_the_summary() {
        let mut post = post();
        post.og_description = Some("Snow, and a gate.".into());
        assert_eq!(post.card().summary, "Snow, and a gate.");
        post.custom_excerpt = Some(" The first day. ".into());
        assert_eq!(post.card().summary, "The first day.");
    }

    #[test]
    fn spoilers_never_show_the_feature_picture() {
        let mut post = post();
        post.tags.push(Tag {
            slug: SPOILERS.into(),
        });
        let card = post.card();
        assert!(card.spoilers);
        assert_eq!(card.picture, None);
        let told = post.told();
        assert_eq!(told.sharing.og_image, None);
        assert_eq!(told.sharing.twitter_image, None);
        // On the tale's own page, behind its note, it's still there.
        assert_eq!(
            told.tale.feature.map(|picture| picture.src).as_deref(),
            Some("/tales/images/2026/12/snow.jpg")
        );
        // A picture chosen for sharing is.
        post.twitter_image =
            Some("https://cms.aetherandallure.com/content/images/2026/12/safe.jpg".into());
        assert_eq!(
            post.card().picture.map(|picture| picture.src).as_deref(),
            Some("/tales/images/2026/12/safe.jpg")
        );
        let told = post.told();
        assert_eq!(
            told.sharing.og_image.map(|picture| picture.src).as_deref(),
            Some("/tales/images/2026/12/safe.jpg")
        );
    }

    #[test]
    fn a_tale_comes_cleaned_with_its_author() {
        let told = post().told();
        let tale = told.tale;
        assert!(
            tale.html
                .contains(r#"<img src="/tales/images/2026/12/gate.jpg" class="kg-image""#),
            "{}",
            tale.html
        );
        assert_eq!(tale.caption.as_deref(), Some("<span>The first snow</span>"));
        let author = tale.author.unwrap();
        assert_eq!(author.name, "Sigrid Halvorsen");
        assert_eq!(
            author.bio.as_deref(),
            Some("A Master Artisan of Sagittarius.")
        );
        assert_eq!(
            author.picture.map(|picture| picture.src).as_deref(),
            Some("/tales/images/2026/12/sigrid.png")
        );
    }

    #[test]
    fn previews_use_the_first_field_that_is_set() {
        let mut post = post();
        let sharing = post.told().sharing;
        assert_eq!(sharing.title, "Day One of Early Access");
        assert_eq!(sharing.description, "A tale by Sigrid Halvorsen.");
        assert_eq!(sharing.og_title, "Day One of Early Access");
        assert_eq!(sharing.twitter_title, "Day One of Early Access");
        assert_eq!(
            sharing.og_image.map(|picture| picture.src).as_deref(),
            Some("/tales/images/2026/12/snow.jpg")
        );
        assert_eq!(sharing.author.as_deref(), Some("Sigrid Halvorsen"));
        assert_eq!(
            sharing.modified.as_deref(),
            Some("2026-12-01T09:58:12.000+00:00")
        );

        post.meta_title = Some("Day One".into());
        post.meta_description = Some("For search engines.".into());
        post.custom_excerpt = Some("The first day.".into());
        post.og_title = Some("Day One, on Facebook".into());
        post.og_image =
            Some("https://cms.aetherandallure.com/content/images/2026/12/card.jpg".into());
        post.twitter_description = Some("On X.".into());
        let sharing = post.told().sharing;
        assert_eq!(sharing.title, "Day One");
        assert_eq!(sharing.description, "For search engines.");
        assert_eq!(sharing.og_title, "Day One, on Facebook");
        assert_eq!(sharing.og_description, "The first day.");
        assert_eq!(sharing.twitter_title, "Day One, on Facebook");
        assert_eq!(sharing.twitter_description, "On X.");
        assert_eq!(
            sharing.twitter_image.map(|picture| picture.src).as_deref(),
            Some("/tales/images/2026/12/card.jpg")
        );
    }

    #[test]
    fn the_general_line_names_the_author() {
        assert_eq!(
            general_line(Some("Sigrid Halvorsen")),
            "A tale by Sigrid Halvorsen."
        );
        assert_eq!(general_line(Some(" ")), "A tale from Tales From Eorzea.");
        assert_eq!(general_line(None), "A tale from Tales From Eorzea.");
    }
}
