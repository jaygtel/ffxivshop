//! The Tales pages themselves: the site's own index.html, from the same
//! release, with each page's title, description and link-preview tags
//! written in. Discord, X, WhatsApp and Facebook read a page's tags without
//! running the site, so they have to be there when the page arrives. The
//! site sets the same title once it's running (src/pages/tales.rs).

use crate::api;
use crate::ghost::Sharing;
use crate::tales::{self, Picture};
use lol_html::html_content::{ContentType, Element};
use lol_html::{HandlerResult, RewriteStrSettings, element, rewrite_str};
use serde_json::{Value, json};

/// The picture link previews of the Tales page share (made the way
/// og-card.png was), with its size and its description for people who
/// can't see it. Tales with spoilers share it too, when they have no
/// picture of their own for sharing.
const CARD_PICTURE: &str = "/assets/img/tales-card.png";
const CARD_SIZE: (u32, u32) = (1200, 630);
const CARD_ALT: &str =
    "Tales From Eorzea: Sigrid Halvorsen's journal of her journey through Evercold.";

/// What the service knows of the site, from shop.toml.
pub struct Site {
    /// [site] in shop.toml. Its address, such as
    /// "https://aetherandallure.com", makes each whole web address
    /// (shop-core's `Site::url`, as the pages' own canonical addresses are
    /// made). Without one, the tags that need a whole web address are left
    /// out.
    pub site: api::Site,
    /// The shop's name: [shop] name.
    pub name: String,
}

/// A picture for link previews.
struct Image {
    /// Its whole web address.
    src: String,
    alt: String,
    /// Its type and size, when they're known.
    kind: Option<&'static str>,
    size: Option<(u32, u32)>,
}

/// The tags a page gets.
struct Tags {
    title: String,
    description: String,
    /// "website" or "article".
    kind: &'static str,
    /// The site's name.
    site_name: String,
    og_title: String,
    og_description: String,
    twitter_title: String,
    twitter_description: String,
    /// The page's own whole web address.
    url: Option<String>,
    og_image: Option<Image>,
    twitter_image: Option<Image>,
    /// For an article: who wrote it, and when it was published and updated.
    author: Option<String>,
    published: Option<String>,
    modified: Option<String>,
    /// Structured data, for search engines.
    structured: Value,
}

impl Site {
    /// A whole web address for something on the site.
    fn whole(&self, path: &str) -> Option<String> {
        if path.starts_with("https://") {
            return Some(path.to_string());
        }
        path.starts_with('/').then(|| self.site.url(path)).flatten()
    }

    /// The Tales card, which link previews of the Tales page share.
    fn card(&self) -> Option<Image> {
        Some(Image {
            src: self.whole(CARD_PICTURE)?,
            alt: CARD_ALT.to_string(),
            kind: Some("image/png"),
            size: Some(CARD_SIZE),
        })
    }

    /// A tale's picture for link previews: the Tales card without one.
    fn image(&self, picture: Option<&Picture>) -> Option<Image> {
        picture
            .and_then(|picture| {
                Some(Image {
                    src: self.whole(&picture.src)?,
                    alt: picture.alt.clone(),
                    kind: None,
                    size: None,
                })
            })
            .or_else(|| self.card())
    }

    fn publisher(&self) -> Value {
        match self.site.url("") {
            Some(address) => json!({"@type": "Organization", "name": self.name, "url": address}),
            None => json!({"@type": "Organization", "name": self.name}),
        }
    }
}

/// The Tales page, with its own tags.
pub fn list(template: &str, site: &Site) -> String {
    let url = site.whole(tales::ADDRESS);
    let mut structured = json!({
        "@context": "https://schema.org",
        "@type": "Blog",
        "name": tales::NAME,
        "description": tales::ABOUT,
        "publisher": site.publisher(),
    });
    if let Some(url) = &url {
        structured["url"] = json!(url);
    }
    write(
        template,
        &Tags {
            title: tales::list_title(&site.name),
            description: tales::ABOUT.to_string(),
            kind: "website",
            site_name: site.name.clone(),
            og_title: tales::NAME.to_string(),
            og_description: tales::ABOUT.to_string(),
            twitter_title: tales::NAME.to_string(),
            twitter_description: tales::ABOUT.to_string(),
            url,
            og_image: site.card(),
            twitter_image: site.card(),
            author: None,
            published: None,
            modified: None,
            structured,
        },
    )
}

/// A tale's page, with its own tags.
pub fn tale(template: &str, site: &Site, slug: &str, title: &str, sharing: &Sharing) -> String {
    let url = site.whole(&tales::address(slug));
    let og_image = site.image(sharing.og_image.as_ref());
    let twitter_image = site.image(sharing.twitter_image.as_ref().or(sharing.og_image.as_ref()));
    let mut structured = json!({
        "@context": "https://schema.org",
        "@type": "BlogPosting",
        "headline": title,
        "description": sharing.description,
        "datePublished": sharing.published,
        "isPartOf": {"@type": "Blog", "name": tales::NAME},
        "publisher": site.publisher(),
    });
    if let Some(modified) = &sharing.modified {
        structured["dateModified"] = json!(modified);
    }
    if let Some(author) = &sharing.author {
        structured["author"] = json!({"@type": "Person", "name": author});
    }
    if let Some(image) = &og_image {
        structured["image"] = json!(image.src);
    }
    if let Some(url) = &url {
        structured["url"] = json!(url);
        structured["mainEntityOfPage"] = json!(url);
    }
    if let Some(list) = site.whole(tales::ADDRESS) {
        structured["isPartOf"]["url"] = json!(list);
    }
    write(
        template,
        &Tags {
            title: tales::tab_title(&sharing.title),
            description: sharing.description.clone(),
            kind: "article",
            site_name: site.name.clone(),
            og_title: sharing.og_title.clone(),
            og_description: sharing.og_description.clone(),
            twitter_title: sharing.twitter_title.clone(),
            twitter_description: sharing.twitter_description.clone(),
            url,
            og_image,
            twitter_image,
            author: sharing.author.clone(),
            published: Some(sharing.published.clone()).filter(|date| !date.is_empty()),
            modified: sharing.modified.clone(),
            structured,
        },
    )
}

/// Text for inside an element.
fn text(words: &str) -> String {
    words
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Text for inside an attribute's quotes.
fn attribute(words: &str) -> String {
    text(words).replace('"', "&quot;").replace('\'', "&#39;")
}

/// The page's tags, one to a line, as index.html sets them out.
fn tags(tags: &Tags) -> String {
    let mut lines = vec![format!("<title>{}</title>", text(&tags.title))];
    let mut name = |key: &str, value: &str| {
        lines.push(format!(
            r#"<meta name="{key}" content="{}">"#,
            attribute(value)
        ));
    };
    name("description", &tags.description);
    if let Some(author) = &tags.author {
        name("author", author);
    }
    let mut property = |key: &str, value: &str| {
        lines.push(format!(
            r#"<meta property="{key}" content="{}">"#,
            attribute(value)
        ));
    };
    property("og:type", tags.kind);
    property("og:site_name", &tags.site_name);
    property("og:title", &tags.og_title);
    property("og:description", &tags.og_description);
    if let Some(url) = &tags.url {
        property("og:url", url);
    }
    if let Some(image) = &tags.og_image {
        property("og:image", &image.src);
        if let Some(kind) = image.kind {
            property("og:image:type", kind);
        }
        if let Some((width, height)) = image.size {
            property("og:image:width", &width.to_string());
            property("og:image:height", &height.to_string());
        }
        if !image.alt.is_empty() {
            property("og:image:alt", &image.alt);
        }
    }
    if let Some(published) = &tags.published {
        property("article:published_time", published);
    }
    if let Some(modified) = &tags.modified {
        property("article:modified_time", modified);
    }
    let mut name = |key: &str, value: &str| {
        lines.push(format!(
            r#"<meta name="{key}" content="{}">"#,
            attribute(value)
        ));
    };
    name("twitter:card", "summary_large_image");
    name("twitter:title", &tags.twitter_title);
    name("twitter:description", &tags.twitter_description);
    if let Some(image) = &tags.twitter_image {
        name("twitter:image", &image.src);
        if !image.alt.is_empty() {
            name("twitter:image:alt", &image.alt);
        }
    }
    if let Some(url) = &tags.url {
        lines.push(format!(
            r#"<link rel="canonical" href="{}">"#,
            attribute(url)
        ));
    }
    // Inside a script, so nothing in it may look like the script's end.
    let structured = tags
        .structured
        .to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026");
    lines.push(format!(
        r#"<script type="application/ld+json">{structured}</script>"#
    ));
    lines.join("\n    ")
}

/// Takes a tag out of the page.
fn removed(el: &mut Element) -> HandlerResult {
    el.remove();
    Ok(())
}

/// `template` with its title, description and preview tags replaced by
/// these. The page's other tags, such as its script and stylesheet, stay as
/// they are.
fn write(template: &str, page: &Tags) -> String {
    let block = tags(page);
    let mut done = false;
    let replace_author = page.author.is_some();
    let written = rewrite_str(
        template,
        RewriteStrSettings::new()
            .append_element_content_handler(element!("head title", |el| {
                if done {
                    el.remove();
                } else {
                    el.replace(&block, ContentType::Html);
                    done = true;
                }
                Ok(())
            }))
            .append_element_content_handler(element!(r#"meta[name="description"]"#, removed))
            .append_element_content_handler(element!(r#"meta[property^="og:"]"#, removed))
            .append_element_content_handler(element!(r#"meta[property^="article:"]"#, removed))
            .append_element_content_handler(element!(r#"meta[name^="twitter:"]"#, removed))
            .append_element_content_handler(element!(r#"link[rel="canonical"]"#, removed))
            .append_element_content_handler(element!(
                r#"script[type="application/ld+json"]"#,
                removed
            ))
            .append_element_content_handler(element!(r#"meta[name="author"]"#, |el| {
                if replace_author {
                    el.remove();
                }
                Ok(())
            })),
    );
    match written {
        Ok(written) => written,
        Err(problem) => {
            println!("Could not write a Tales page's tags ({problem}); sending it without them");
            template.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The site's own index.html.
    const TEMPLATE: &str = include_str!("../../index.html");

    fn site() -> Site {
        at(Some("https://aetherandallure.com"))
    }

    /// The site at `address`, written as shop.toml may write it.
    fn at(address: Option<&str>) -> Site {
        Site {
            site: api::Site {
                address: address.map(String::from),
                copyright: "Jason Telford".into(),
                since: 2026,
            },
            name: "Aether & Allure".into(),
        }
    }

    fn sharing() -> Sharing {
        Sharing {
            title: "Day One".into(),
            description: "The first day, in the snow.".into(),
            og_title: "Day One of Early Access".into(),
            og_description: "The first day, in the snow.".into(),
            twitter_title: "Day One of Early Access".into(),
            twitter_description: "The first day, in the snow.".into(),
            og_image: Some(Picture {
                src: "/tales/images/2026/12/snow.jpg".into(),
                srcset: None,
                alt: "Snow on the road".into(),
            }),
            twitter_image: None,
            author: Some("Sigrid Halvorsen".into()),
            published: "2026-12-01T10:00:00.000+00:00".into(),
            modified: Some("2026-12-01T09:58:12.000+00:00".into()),
        }
    }

    /// How many times `needle` is in `page`.
    fn count(page: &str, needle: &str) -> usize {
        page.matches(needle).count()
    }

    #[test]
    fn the_tales_page_has_its_own_tags() {
        let page = list(TEMPLATE, &site());
        for tag in [
            "<title>Tales From Eorzea – Aether &amp; Allure</title>",
            r#"<meta name="description" content="Sigrid Halvorsen&#39;s journal of her journey through Evercold.">"#,
            r#"<meta property="og:type" content="website">"#,
            r#"<meta property="og:title" content="Tales From Eorzea">"#,
            r#"<meta property="og:url" content="https://aetherandallure.com/tales">"#,
            r#"<meta property="og:image" content="https://aetherandallure.com/assets/img/tales-card.png">"#,
            r#"<meta property="og:image:width" content="1200">"#,
            r#"<meta property="og:site_name" content="Aether &amp; Allure">"#,
            r#"<meta name="twitter:card" content="summary_large_image">"#,
            r#"<link rel="canonical" href="https://aetherandallure.com/tales">"#,
            r#""@type":"Blog""#,
        ] {
            assert_eq!(count(&page, tag), 1, "{tag} in\n{page}");
        }
        // The site's own tags for the homepage are gone, apart from its
        // author, and its script and styles stay.
        assert_eq!(count(&page, "<title>"), 1);
        assert_eq!(count(&page, "og-card.png"), 1, "{page}");
        assert_eq!(
            count(&page, r#"<meta name="author" content="Jason Telford">"#),
            1
        );
        assert_eq!(count(&page, "data-trunk"), count(TEMPLATE, "data-trunk"));
        assert_eq!(count(&page, "og:description"), 1);
        assert_eq!(count(&page, "twitter:image:alt"), 1);
    }

    #[test]
    fn a_tale_has_its_own_tags() {
        let page = tale(
            TEMPLATE,
            &site(),
            "day-one",
            "Day One of Early Access",
            &sharing(),
        );
        for tag in [
            "<title>Day One – Tales From Eorzea</title>",
            r#"<meta name="description" content="The first day, in the snow.">"#,
            r#"<meta name="author" content="Sigrid Halvorsen">"#,
            r#"<meta property="og:type" content="article">"#,
            r#"<meta property="og:title" content="Day One of Early Access">"#,
            r#"<meta property="og:url" content="https://aetherandallure.com/tales/day-one">"#,
            r#"<meta property="og:image" content="https://aetherandallure.com/tales/images/2026/12/snow.jpg">"#,
            r#"<meta property="og:image:alt" content="Snow on the road">"#,
            r#"<meta property="article:published_time" content="2026-12-01T10:00:00.000+00:00">"#,
            r#"<meta property="article:modified_time" content="2026-12-01T09:58:12.000+00:00">"#,
            r#"<meta name="twitter:image" content="https://aetherandallure.com/tales/images/2026/12/snow.jpg">"#,
            r#"<link rel="canonical" href="https://aetherandallure.com/tales/day-one">"#,
            r#""@type":"BlogPosting""#,
            r#""headline":"Day One of Early Access""#,
        ] {
            assert_eq!(count(&page, tag), 1, "{tag} in\n{page}");
        }
        assert_eq!(count(&page, "Jason Telford"), 0);
        // A picture of unknown size says nothing of its size.
        assert_eq!(count(&page, "og:image:width"), 0);
    }

    #[test]
    fn without_a_picture_a_tale_shares_the_tales_card() {
        let mut sharing = sharing();
        sharing.og_image = None;
        let page = tale(TEMPLATE, &site(), "day-one", "Day One", &sharing);
        assert_eq!(
            count(
                &page,
                r#"<meta property="og:image" content="https://aetherandallure.com/assets/img/tales-card.png">"#
            ),
            1
        );
        assert_eq!(
            count(
                &page,
                r#"<meta name="twitter:image" content="https://aetherandallure.com/assets/img/tales-card.png">"#
            ),
            1
        );
    }

    #[test]
    fn nothing_from_ghost_can_break_out_of_its_tag() {
        let mut sharing = sharing();
        sharing.title = "</title><script>alert(1)</script>".into();
        sharing.description = r#"" onload="alert(2)"#.into();
        sharing.og_title = "</script><script>alert(3)</script>".into();
        let page = tale(
            TEMPLATE,
            &site(),
            "day-one",
            &sharing.og_title.clone(),
            &sharing,
        );
        assert!(!page.contains("<script>alert"), "{page}");
        assert!(
            page.contains(
                "&lt;/title&gt;&lt;script&gt;alert(1)&lt;/script&gt; – Tales From Eorzea"
            )
        );
        assert!(page.contains(r#"content="&quot; onload=&quot;alert(2)""#));
        assert!(page.contains(
            r#""headline":"\u003c/script\u003e\u003cscript\u003ealert(3)\u003c/script\u003e""#
        ));
    }

    #[test]
    fn without_the_site_address_whole_addresses_are_left_out() {
        let site = at(None);
        let page = tale(TEMPLATE, &site, "day-one", "Day One", &sharing());
        assert_eq!(count(&page, "og:url"), 0);
        assert_eq!(count(&page, "canonical"), 0);
        assert_eq!(count(&page, "og:image"), 0);
        assert_eq!(
            count(&page, "<title>Day One – Tales From Eorzea</title>"),
            1
        );
    }
}
