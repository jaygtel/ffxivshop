//! Cleaning Ghost's HTML before the site shows it.
//!
//! Ghost writes each tale as HTML, with its own cards (pictures, galleries,
//! quotes, callouts, dividers, toggles and more), and with addresses on its
//! own site, cms.aetherandallure.com. Before a tale reaches the site:
//!
//! - pictures on cms get their address under /tales/images/, and links to
//!   tales on cms their page under /tales, so visitors only ever see the
//!   shop's own site;
//! - toggle cards become spoiler blocks, closed until clicked (`<details>`);
//! - each gallery picture gets its share of its row, which Ghost's own theme
//!   works out with a script;
//! - cards that need Ghost's own scripts, an embedded player or a member's
//!   account (videos, audio, embeds, sign-up forms and calls to action) are
//!   left out;
//! - then everything goes through an allow-list: a fixed set of elements,
//!   attributes and Ghost's card classes, which the site's stylesheet
//!   styles. Anything that could run a script goes: script and style
//!   elements, event attributes, javascript: links, iframes and the like.
//!
//! It all happens here, on the server, so the site needs no extra code.

use crate::tales;
use lol_html::html_content::Element;
use lol_html::{HandlerResult, RewriteStrSettings, element, rewrite_str};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// The start of the addresses of Ghost's own pictures and pages, such as
/// "https://cms.aetherandallure.com", from a post's address there (Ghost
/// gives each post's address with it). None if `url` isn't a web address.
pub fn origin(url: &str) -> Option<&str> {
    let start = if url.starts_with("https://") {
        "https://".len()
    } else if url.starts_with("http://") {
        "http://".len()
    } else {
        return None;
    };
    let end = url[start..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |at| start + at);
    (end > start).then(|| &url[..end])
}

/// The rest of `address` when it's on `origin`, always starting with a /,
/// such as "/content/images/2026/12/snow.jpg" or "/day-one/".
fn on_cms<'a>(address: &'a str, origin: &str) -> Option<&'a str> {
    if origin.is_empty() {
        return None;
    }
    let head = address.get(..origin.len())?;
    if !head.eq_ignore_ascii_case(origin) {
        return None;
    }
    match &address[origin.len()..] {
        "" => Some("/"),
        rest if rest.starts_with(['/', '?', '#']) => Some(rest),
        _ => None,
    }
}

/// Whether `path`, under Ghost's /content/images/, is safe to ask Ghost for:
/// letters, digits and the few marks Ghost keeps in file names (it changes
/// any others to hyphens), with no empty, `.` or `..` parts.
pub fn is_picture_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-@".contains(&b))
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Where the tales' pictures are on the site. The service reads them from
/// Ghost and answers for everything under it, so the site's nginx and
/// `trunk serve` both pass /tales/ on to it (deploy/nginx.conf and
/// Trunk.toml).
pub const PICTURES: &str = "/tales/images/";

/// Where the site shows a picture: Ghost's own pictures under
/// /tales/images/, and pictures elsewhere on the web where they are, as
/// long as they're on https. None for anything else, which is left out.
pub fn picture(src: &str, origin: &str) -> Option<String> {
    let src = src.trim();
    if let Some(rest) = on_cms(src, origin) {
        let path = rest.split(['?', '#']).next().unwrap_or_default();
        let path = path.strip_prefix("/content/images/")?;
        return is_picture_path(path).then(|| format!("{PICTURES}{path}"));
    }
    src.starts_with("https://").then(|| src.to_string())
}

/// The widths Ghost makes of each of its pictures, besides the picture
/// itself (its contentImageSizes).
const WIDTHS: [u32; 4] = [600, 1000, 1600, 2400];

/// The same picture at the widths Ghost makes, as an `<img>`'s srcset, for
/// one of Ghost's own pictures that it can make smaller (a JPEG, PNG or
/// WebP). Ghost never makes a picture wider than it is.
pub fn widths(src: &str) -> Option<String> {
    let path = src.strip_prefix(PICTURES)?;
    if path.starts_with("size/") {
        return None;
    }
    let extension = path.rsplit_once('.')?.1.to_ascii_lowercase();
    if !["jpg", "jpeg", "png", "webp"].contains(&extension.as_str()) {
        return None;
    }
    Some(
        WIDTHS
            .iter()
            .map(|width| format!("{PICTURES}size/w{width}/{path} {width}w"))
            .collect::<Vec<_>>()
            .join(", "),
    )
}

/// A srcset with each of its pictures given its address on the site, and
/// those that would be left out dropped. None if none are left.
fn srcset(value: &str, origin: &str) -> Option<String> {
    let kept: Vec<String> = value
        .split(',')
        .filter_map(|candidate| {
            let candidate = candidate.trim();
            let (src, width) = candidate
                .split_once(char::is_whitespace)
                .map_or((candidate, ""), |(src, width)| (src, width.trim()));
            let src = picture(src, origin)?;
            Some(if width.is_empty() {
                src
            } else {
                format!("{src} {width}")
            })
        })
        .collect();
    (!kept.is_empty()).then(|| kept.join(", "))
}

/// Where a link in a tale goes. On cms: a tale's address becomes its page
/// under /tales, a picture its address under /tales/images/, and anything
/// else of Ghost's own becomes the Tales page, as cms itself sends visitors
/// there. Files and media on cms, and links elsewhere, stay as they are.
pub fn link(href: &str, origin: &str) -> String {
    let href = href.trim();
    let Some(rest) = on_cms(href, origin) else {
        return href.to_string();
    };
    let path = rest.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/content/images/") {
        return picture(href, origin).unwrap_or_else(|| tales::ADDRESS.to_string());
    }
    if path.starts_with("/content/") {
        return href.to_string();
    }
    let slug = path.trim_start_matches('/');
    let slug = slug.strip_suffix('/').unwrap_or(slug);
    if tales::is_slug(slug) {
        tales::address(slug)
    } else {
        tales::ADDRESS.to_string()
    }
}

/// Ghost's cards that are left out: they need Ghost's own scripts, an
/// embedded player or a member's account.
const LEFT_OUT: [&str; 6] = [
    ".kg-video-card",
    ".kg-audio-card",
    ".kg-embed-card",
    ".kg-signup-card",
    ".kg-cta-card",
    ".kg-transistor-card",
];

/// Cleans a tale's HTML, or a picture's caption, for the site. `origin` is
/// where Ghost's own pictures and pages are (see `origin`).
pub fn html(html: &str, origin: &str) -> String {
    let ready = match rewrite(html, origin) {
        Ok(ready) => ready,
        // Only seen with HTML too big to rewrite. The allow-list still
        // cleans it; its pictures on cms are just left out.
        Err(problem) => {
            println!("Could not rewrite a tale's HTML ({problem}); cleaning it as it is");
            html.to_string()
        }
    };
    cleaner().clean(&ready).to_string()
}

/// Ghost's cards made ready for cleaning: see the top of this file.
fn rewrite(html: &str, origin: &str) -> Result<String, String> {
    // Each gallery picture's width divided by its height, in order. A
    // gallery picture's box comes before the picture, so they're found
    // first, then written in.
    let ratios = RefCell::new(Vec::<f64>::new());
    rewrite_str(
        html,
        RewriteStrSettings::new()
            .append_element_content_handler(element!(".kg-gallery-image", |_| {
                ratios.borrow_mut().push(1.0);
                Ok(())
            }))
            .append_element_content_handler(element!(".kg-gallery-image img", |img| {
                let size = |name: &str| {
                    img.get_attribute(name)
                        .and_then(|value| value.trim().parse::<f64>().ok())
                        .filter(|size| size.is_finite() && *size > 0.0)
                };
                if let (Some(width), Some(height), Some(ratio)) = (
                    size("width"),
                    size("height"),
                    ratios.borrow_mut().last_mut(),
                ) {
                    *ratio = width / height;
                }
                Ok(())
            })),
    )
    .map_err(|e| e.to_string())?;

    let mut next_ratio = ratios.into_inner().into_iter();
    let mut settings = RewriteStrSettings::new();
    for card in LEFT_OUT {
        settings = settings.append_element_content_handler(element!(card, |el| {
            el.remove();
            Ok(())
        }));
    }
    let settings = settings
        .append_element_content_handler(element!(".kg-toggle-card", |el| {
            el.set_tag_name("details")?;
            el.remove_attribute("data-kg-toggle-state");
            Ok(())
        }))
        .append_element_content_handler(element!(".kg-toggle-card .kg-toggle-heading", |el| {
            el.set_tag_name("summary")?;
            Ok(())
        }))
        .append_element_content_handler(element!(".kg-toggle-card .kg-toggle-heading-text", |el| {
            el.set_tag_name("span")?;
            Ok(())
        }))
        .append_element_content_handler(element!(".kg-toggle-card .kg-toggle-card-icon", |el| {
            el.remove();
            Ok(())
        }))
        .append_element_content_handler(element!(".kg-gallery-image", |el| {
            let ratio = next_ratio.next().unwrap_or(1.0);
            el.set_attribute("style", &format!("flex: {ratio:.4} 1 0%"))?;
            Ok(())
        }))
        .append_element_content_handler(element!("img", |el| {
            match el
                .get_attribute("src")
                .and_then(|src| picture(&src, origin))
            {
                Some(src) => el.set_attribute("src", &src)?,
                None => el.remove(),
            }
            new_srcset(el, origin)
        }))
        .append_element_content_handler(element!("source", |el| new_srcset(el, origin)))
        .append_element_content_handler(element!("a[href]", |el| {
            if let Some(href) = el.get_attribute("href") {
                el.set_attribute("href", &link(&href, origin))?;
            }
            Ok(())
        }));
    rewrite_str(html, settings).map_err(|e| e.to_string())
}

/// Gives an element's srcset its pictures' addresses on the site.
fn new_srcset(el: &mut Element, origin: &str) -> HandlerResult {
    if let Some(value) = el.get_attribute("srcset") {
        match srcset(&value, origin) {
            Some(value) => el.set_attribute("srcset", &value)?,
            None => el.remove_attribute("srcset"),
        }
    }
    Ok(())
}

/// The elements a tale can have.
const ELEMENTS: &str = "a abbr b blockquote br cite code dd del details div dl dt em figcaption \
    figure h1 h2 h3 h4 h5 h6 hr i img ins kbd li mark ol p picture pre q s small source span \
    strong sub summary sup table tbody td tfoot th thead tr u ul wbr";

/// Elements that are left out along with everything inside them.
const CLEARED: &str = "audio button canvas embed form iframe math noscript object script \
    select style svg template textarea video";

/// Ghost's classes that the site's stylesheet styles, by element.
fn classes() -> HashMap<&'static str, HashSet<&'static str>> {
    HashMap::from([
        (
            "figure",
            HashSet::from([
                "kg-card",
                "kg-image-card",
                "kg-gallery-card",
                "kg-code-card",
                "kg-width-wide",
                "kg-width-full",
                "kg-card-hascaption",
            ]),
        ),
        ("img", HashSet::from(["kg-image"])),
        (
            "div",
            HashSet::from([
                "kg-card",
                "kg-gallery-container",
                "kg-gallery-row",
                "kg-gallery-image",
                "kg-callout-card",
                "kg-callout-card-grey",
                "kg-callout-card-white",
                "kg-callout-card-blue",
                "kg-callout-card-green",
                "kg-callout-card-yellow",
                "kg-callout-card-red",
                "kg-callout-card-pink",
                "kg-callout-card-purple",
                "kg-callout-card-accent",
                "kg-callout-emoji",
                "kg-callout-text",
                "kg-toggle-content",
            ]),
        ),
        ("blockquote", HashSet::from(["kg-blockquote-alt"])),
        ("details", HashSet::from(["kg-card", "kg-toggle-card"])),
        ("summary", HashSet::from(["kg-toggle-heading"])),
        ("span", HashSet::from(["kg-toggle-heading-text"])),
    ])
}

/// Whether every picture in a srcset is on the site or on https.
fn safe_srcset(value: &str) -> bool {
    value.split(',').all(|candidate| {
        let src = candidate.split_whitespace().next().unwrap_or_default();
        (src.starts_with('/') && !src.starts_with("//")) || src.starts_with("https://")
    })
}

/// The allow-list, made once.
fn cleaner() -> &'static ammonia::Builder<'static> {
    static CLEANER: OnceLock<ammonia::Builder<'static>> = OnceLock::new();
    CLEANER.get_or_init(|| {
        let mut builder = ammonia::Builder::empty();
        builder
            .add_tags(ELEMENTS.split_whitespace())
            .clean_content_tags(CLEARED.split_whitespace().collect())
            .generic_attributes(HashSet::from(["lang"]))
            .tag_attributes(HashMap::from([
                ("a", HashSet::from(["href", "title"])),
                (
                    "img",
                    HashSet::from([
                        "src", "srcset", "sizes", "alt", "title", "width", "height", "loading",
                    ]),
                ),
                (
                    "source",
                    HashSet::from(["srcset", "sizes", "type", "media"]),
                ),
                ("ol", HashSet::from(["start"])),
                ("td", HashSet::from(["colspan", "rowspan"])),
                ("th", HashSet::from(["colspan", "rowspan", "scope"])),
                // Only a gallery picture's share of its row (`flex`).
                ("div", HashSet::from(["style"])),
            ]))
            .filter_style_properties(HashSet::from(["flex"]))
            .allowed_classes(classes())
            .url_schemes(HashSet::from(["http", "https", "mailto"]))
            .url_relative(ammonia::UrlRelative::PassThrough)
            .link_rel(Some("noopener noreferrer"))
            .strip_comments(true)
            .attribute_filter(|_, attribute, value| {
                if attribute == "srcset" && !safe_srcset(value) {
                    None
                } else {
                    Some(value.into())
                }
            });
        builder
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMS: &str = "https://cms.aetherandallure.com";

    #[test]
    fn ghost_says_where_its_things_are() {
        assert_eq!(
            origin("https://cms.aetherandallure.com/day-one/"),
            Some(CMS)
        );
        assert_eq!(
            origin("http://localhost:2368/day-one/"),
            Some("http://localhost:2368")
        );
        assert_eq!(origin("https://cms.aetherandallure.com"), Some(CMS));
        assert_eq!(origin("/day-one/"), None);
        assert_eq!(origin("https:///day-one/"), None);
    }

    #[test]
    fn pictures_on_cms_come_from_the_site() {
        assert_eq!(
            picture(&format!("{CMS}/content/images/2026/12/snow.jpg"), CMS).as_deref(),
            Some("/tales/images/2026/12/snow.jpg")
        );
        assert_eq!(
            picture(
                &format!("{CMS}/content/images/size/w600/format/webp/2026/12/snow.jpg"),
                CMS
            )
            .as_deref(),
            Some("/tales/images/size/w600/format/webp/2026/12/snow.jpg")
        );
        // Elsewhere on https: as it is.
        assert_eq!(
            picture("https://images.unsplash.com/photo-1?w=2000", CMS).as_deref(),
            Some("https://images.unsplash.com/photo-1?w=2000")
        );
        // Not a picture, not on https, or not safe to ask Ghost for.
        assert_eq!(picture(&format!("{CMS}/content/files/map.pdf"), CMS), None);
        assert_eq!(picture("http://example.com/a.jpg", CMS), None);
        assert_eq!(picture("data:image/png;base64,AAAA", CMS), None);
        assert_eq!(picture("javascript:alert(1)", CMS), None);
        assert_eq!(
            picture(&format!("{CMS}/content/images/../../ghost/api/a.jpg"), CMS),
            None
        );
        // Another site whose name starts the same way.
        assert_eq!(
            picture("https://cms.aetherandallure.com.evil.example/a.jpg", CMS).as_deref(),
            Some("https://cms.aetherandallure.com.evil.example/a.jpg")
        );
    }

    #[test]
    fn ghost_makes_smaller_pictures_of_its_own() {
        assert_eq!(
            widths("/tales/images/2026/12/snow.JPG").as_deref(),
            Some(
                "/tales/images/size/w600/2026/12/snow.JPG 600w, \
                 /tales/images/size/w1000/2026/12/snow.JPG 1000w, \
                 /tales/images/size/w1600/2026/12/snow.JPG 1600w, \
                 /tales/images/size/w2400/2026/12/snow.JPG 2400w"
            )
        );
        assert_eq!(widths("/tales/images/2026/12/map.svg"), None);
        assert_eq!(widths("/tales/images/2026/12/dance.gif"), None);
        assert_eq!(widths("/tales/images/size/w600/2026/12/snow.jpg"), None);
        assert_eq!(widths("https://images.unsplash.com/photo-1.jpg"), None);
    }

    #[test]
    fn links_to_cms_stay_on_the_site() {
        assert_eq!(link(&format!("{CMS}/day-one/"), CMS), "/tales/day-one");
        assert_eq!(link(&format!("{CMS}/day-one/#snow"), CMS), "/tales/day-one");
        assert_eq!(link(&format!("{CMS}/"), CMS), "/tales");
        assert_eq!(link(CMS, CMS), "/tales");
        assert_eq!(link(&format!("{CMS}/tag/evercold/"), CMS), "/tales");
        assert_eq!(
            link(&format!("{CMS}/content/images/2026/12/snow.jpg"), CMS),
            "/tales/images/2026/12/snow.jpg"
        );
        // Files on cms, and links elsewhere, as they are.
        assert_eq!(
            link(&format!("{CMS}/content/files/2026/12/map.pdf"), CMS),
            format!("{CMS}/content/files/2026/12/map.pdf")
        );
        assert_eq!(
            link("https://na.finalfantasyxiv.com/lodestone/", CMS),
            "https://na.finalfantasyxiv.com/lodestone/"
        );
        assert_eq!(link("/shop", CMS), "/shop");
    }

    /// Ghost's toggle card, as its renderer writes it.
    const TOGGLE: &str = r#"
        <div class="kg-card kg-toggle-card" data-kg-toggle-state="close">
            <div class="kg-toggle-heading">
                <h4 class="kg-toggle-heading-text"><span style="white-space: pre-wrap;">Who was at the gate?</span></h4>
                <button class="kg-toggle-card-icon" aria-label="Expand toggle to read content">
                    <svg id="Regular" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                        <path class="cls-1" d="M23.25,7.311,12.53,18.03a.749.749,0,0,1-1.06,0L.75,7.311"></path>
                    </svg>
                </button>
            </div>
            <div class="kg-toggle-content"><p><span style="white-space: pre-wrap;">Nobody we knew.</span></p></div>
        </div>"#;

    /// Takes out the spaces between tags, to compare what's left.
    fn squeezed(html: &str) -> String {
        html.split('\n').map(str::trim).collect::<Vec<_>>().join("")
    }

    #[test]
    fn toggle_cards_become_spoiler_blocks() {
        assert_eq!(
            squeezed(&html(TOGGLE, CMS)),
            "<details class=\"kg-card kg-toggle-card\"><summary class=\"kg-toggle-heading\">\
             <span class=\"kg-toggle-heading-text\"><span>Who was at the gate?</span></span>\
             </summary><div class=\"kg-toggle-content\"><p><span>Nobody we knew.</span></p>\
             </div></details>"
        );
    }

    #[test]
    fn pictures_and_galleries_keep_their_cards() {
        let picture = format!(
            r#"<figure class="kg-card kg-image-card kg-width-wide kg-card-hascaption"><img src="{CMS}/content/images/2026/12/snow.jpg" class="kg-image" alt="Snow over Evercold" loading="lazy" width="2000" height="1125" srcset="{CMS}/content/images/size/w600/2026/12/snow.jpg 600w, {CMS}/content/images/size/w1000/2026/12/snow.jpg 1000w" sizes="(min-width: 1200px) 1200px"><figcaption><span style="white-space: pre-wrap;">The first snow</span></figcaption></figure>"#
        );
        assert_eq!(
            html(&picture, CMS),
            "<figure class=\"kg-card kg-image-card kg-width-wide kg-card-hascaption\">\
             <img src=\"/tales/images/2026/12/snow.jpg\" class=\"kg-image\" alt=\"Snow over Evercold\" \
             loading=\"lazy\" width=\"2000\" height=\"1125\" \
             srcset=\"/tales/images/size/w600/2026/12/snow.jpg 600w, /tales/images/size/w1000/2026/12/snow.jpg 1000w\" \
             sizes=\"(min-width: 1200px) 1200px\"><figcaption><span>The first snow</span></figcaption></figure>"
        );
        let gallery = format!(
            r#"<figure class="kg-card kg-gallery-card kg-width-wide"><div class="kg-gallery-container"><div class="kg-gallery-row"><div class="kg-gallery-image"><img src="{CMS}/content/images/2026/12/a.jpg" width="1600" height="900" loading="lazy" alt=""></div><div class="kg-gallery-image"><img src="{CMS}/content/images/2026/12/b.jpg" width="900" height="1200" loading="lazy" alt=""></div></div></div></figure>"#
        );
        let cleaned = html(&gallery, CMS);
        assert!(
            cleaned.contains(r#"<div class="kg-gallery-image" style="flex:1.7778 1 0%"><img src="/tales/images/2026/12/a.jpg""#),
            "{cleaned}"
        );
        assert!(
            cleaned.contains(r#"<div class="kg-gallery-image" style="flex:0.75 1 0%"><img src="/tales/images/2026/12/b.jpg""#),
            "{cleaned}"
        );
    }

    #[test]
    fn quotes_callouts_and_dividers_keep_their_cards() {
        let tale = r#"<blockquote class="kg-blockquote-alt">We walked on.</blockquote><hr><div class="kg-card kg-callout-card kg-callout-card-blue"><div class="kg-callout-emoji">❄️</div><div class="kg-callout-text">Bring a coat.</div></div>"#;
        assert_eq!(html(tale, CMS), tale);
    }

    #[test]
    fn players_embeds_and_forms_are_left_out() {
        let tale = format!(
            r#"<p>Before.</p><figure class="kg-card kg-embed-card"><iframe src="https://www.youtube.com/embed/x"></iframe><figcaption>A video</figcaption></figure><figure class="kg-card kg-video-card"><div class="kg-video-container"><video src="{CMS}/content/media/2026/12/a.mp4"></video><div class="kg-video-time">0:00</div></div></figure><div class="kg-card kg-signup-card"><form><input type="email"></form><h2>Sign up</h2></div><p>After.</p>"#
        );
        assert_eq!(html(&tale, CMS), "<p>Before.</p><p>After.</p>");
    }

    #[test]
    fn nothing_that_runs_a_script_gets_through() {
        let tale = r#"<p onclick="alert(1)">Hi<script>alert(2)</script><style>p{}</style></p><a href="javascript:alert(3)">x</a><img src="x" onerror="alert(4)"><iframe src="https://evil.example"></iframe><svg><script>alert(5)</script></svg><p style="background:url(javascript:alert(6))">y</p><div style="flex: 1; position: fixed">z</div><a href="https://example.com" target="_blank">ok</a>"#;
        assert_eq!(
            html(tale, CMS),
            "<p>Hi</p><a rel=\"noopener noreferrer\">x</a><p>y</p><div style=\"flex:1\">z</div>\
             <a href=\"https://example.com\" rel=\"noopener noreferrer\">ok</a>"
        );
    }

    #[test]
    fn links_in_a_tale_stay_on_the_site() {
        let tale = format!(r#"<p>See <a href="{CMS}/arrival/">Arrival</a>.</p>"#);
        assert_eq!(
            html(&tale, CMS),
            "<p>See <a href=\"/tales/arrival\" rel=\"noopener noreferrer\">Arrival</a>.</p>"
        );
    }
}
