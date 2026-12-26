//! A picture from a link: the link's image itself, or the picture a
//! product page shows for itself (`og:image`, then `twitter:image`, then
//! schema.org `Product.image`), fetched with the link parser's client and
//! address rules.

use super::{ScraperService, fetch};
use crate::error::{AppError, AppResult};
use scraper::{Html, Selector};
use std::sync::LazyLock;
use url::Url;

static META: LazyLock<Selector> = LazyLock::new(|| Selector::parse("meta").unwrap());

/// The meta tags that name a page's picture, best first.
const TAGS: [&str; 4] = [
    "og:image",
    "og:image:secure_url",
    "twitter:image",
    "twitter:image:src",
];

/// The page's own picture, resolved against `base` (the page's final
/// address), so a relative (`/img/a.jpg`) or protocol-relative
/// (`//cdn.example.com/a.jpg`) link works. Only http(s) links count.
pub fn page_image(html: &str, base: &Url) -> Option<Url> {
    let doc = Html::parse_document(html);
    let resolve = |link: &str| {
        let link = link.trim();
        (!link.is_empty())
            .then(|| base.join(link).ok())
            .flatten()
            .filter(|u| matches!(u.scheme(), "http" | "https"))
    };
    let mut tagged: [Option<Url>; TAGS.len()] = Default::default();
    for m in doc.select(&META) {
        let el = m.value();
        let key = el
            .attr("property")
            .or_else(|| el.attr("name"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        if let Some(at) = TAGS.iter().position(|t| *t == key)
            && tagged[at].is_none()
        {
            tagged[at] = el.attr("content").and_then(resolve);
        }
    }
    tagged
        .into_iter()
        .flatten()
        .next()
        .or_else(|| super::structured::product_images(&doc).find_map(|i| resolve(&i)))
}

/// A picture fetched from a link, not yet checked by its bytes.
pub struct LinkedPicture {
    pub bytes: Vec<u8>,
    /// The last part of the picture's address, when it looks like a file
    /// name (`x1c.png`).
    pub original_name: Option<String>,
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::BadRequest(msg.into())
}

const BLOCKED: &str = "The site blocked automated access, so the picture couldn't be fetched. \
                       Save the picture and upload it instead.";

fn is_image(content_type: Option<&str>) -> bool {
    content_type.is_some_and(|c| c.starts_with("image/"))
}

/// A type that says nothing about what the bytes are: some CDNs serve
/// pictures this way, so the bytes decide.
fn is_untyped(content_type: Option<&str>) -> bool {
    matches!(
        content_type,
        None | Some("application/octet-stream" | "binary/octet-stream")
    )
}

/// What an answer is.
#[derive(Debug, PartialEq, Eq)]
enum Kind {
    Image,
    Page,
    Other,
}

/// From the declared type; an untyped answer is a picture if its bytes are
/// one, a page if they look like HTML.
fn kind_of(content_type: Option<&str>, body: &[u8]) -> Kind {
    match content_type {
        ct if is_image(ct) => Kind::Image,
        Some("text/html" | "application/xhtml+xml") => Kind::Page,
        ct if is_untyped(ct) => {
            if crate::models::sniff_image(body).is_some() {
                Kind::Image
            } else if looks_like_html(body) {
                Kind::Page
            } else {
                Kind::Other
            }
        }
        _ => Kind::Other,
    }
}

fn looks_like_html(body: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&body[..body.len().min(1024)]).to_ascii_lowercase();
    let head = head.trim_start_matches('\u{feff}').trim_start();
    head.starts_with('<') && (head.contains("<html") || head.contains("<!doctype html"))
}

const NOT_A_LINK: &str =
    "That isn't a link to a web page. It needs to start with http:// or https://.";
const OWN_NETWORK: &str = "That link points to this computer or your own network. \
     Rollcall only fetches pictures from the internet.";

/// A failed download in words, from the network library's error.
fn failed_download(what: &str, e: &anyhow::Error) -> String {
    let http = e.chain().find_map(|c| c.downcast_ref::<reqwest::Error>());
    let chain = format!("{e:#}");
    if chain.contains("private address") {
        OWN_NETWORK.to_string()
    } else if chain.contains("too many redirects") {
        format!("Couldn't download {what}: it redirects too many times.")
    } else if http.is_some_and(reqwest::Error::is_timeout) {
        format!(
            "Couldn't download {what}: it took too long to answer. Try again, or save the \
             picture and upload it."
        )
    } else {
        format!("Couldn't reach {what}. Check the link, or save the picture and upload it.")
    }
}

/// The last part of `url`'s path, if it looks like a file name.
fn file_name(url: &Url) -> Option<String> {
    let last = url.path_segments()?.next_back()?;
    let (stem, ext) = last.rsplit_once('.')?;
    let plain = |s: &str| {
        s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (!stem.is_empty()
        && (1..=5).contains(&ext.len())
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
        && plain(stem)
        && last.len() <= 200)
        .then(|| last.to_string())
}

impl ScraperService {
    /// The picture `raw_url` leads to: the image itself if it answers with
    /// one, else the page's own picture. A page keeps the parser's size
    /// limit; a picture may be up to `max_bytes`. Anything that isn't a
    /// picture, or a page with one, is a 400 with a plain message.
    pub async fn fetch_picture(&self, raw_url: &str, max_bytes: usize) -> AppResult<LinkedPicture> {
        let url = Url::parse(raw_url.trim())
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
            .ok_or_else(|| bad(NOT_A_LINK))?;
        let page_limit = self.cfg.max_body_bytes;
        let first = self
            .download(&url, "the page", |ct| {
                if is_image(ct) || is_untyped(ct) {
                    max_bytes
                } else {
                    page_limit
                }
            })
            .await?;
        let kind = kind_of(first.content_type.as_deref(), &first.body);
        let image = if kind == Kind::Image {
            first
        } else if kind == Kind::Page {
            // An untyped page was read with the picture limit: a page keeps its own.
            let body = &first.body[..first.body.len().min(page_limit)];
            let html = String::from_utf8_lossy(body);
            let blocked = fetch::looks_blocked(first.status, &html)
                || (super::sites::amazon::matches_host(
                    first.final_url.host_str().unwrap_or_default(),
                ) && super::sites::amazon::is_blocked(&Html::parse_document(&html)));
            if blocked {
                return Err(bad(BLOCKED));
            }
            let link = page_image(&html, &first.final_url).ok_or_else(|| {
                bad(
                    "There's no picture on that page. Try a link to the picture itself, \
                     or save it and upload it.",
                )
            })?;
            let image = self.download(&link, "the picture", |_| max_bytes).await?;
            if kind_of(image.content_type.as_deref(), &image.body) != Kind::Image {
                return Err(bad(
                    "The page names a picture, but its link isn't a picture. \
                     Try a link to the picture itself, or save it and upload it.",
                ));
            }
            image
        } else {
            return Err(bad(
                "That link isn't a picture or a page with one. Try a link to a product page \
                 or to the picture itself.",
            ));
        };
        if image.truncated {
            return Err(bad(format!(
                "That picture is larger than {} MB, the most a photo can be.",
                max_bytes / (1024 * 1024)
            )));
        }
        Ok(LinkedPicture {
            original_name: file_name(&image.final_url),
            bytes: image.body,
        })
    }

    /// One download under the link parser's address rules; a blocked or
    /// failed answer is a plain 400.
    async fn download(
        &self,
        url: &Url,
        what: &str,
        max_bytes: impl FnOnce(Option<&str>) -> usize,
    ) -> AppResult<fetch::FetchedBytes> {
        // The scheme and host were checked already, so a refusal here is
        // about where the address points.
        match fetch::validate_target(url, self.cfg.allows_private_hosts()).await {
            Ok(fetch::Target::Ok) => {}
            Ok(fetch::Target::Unresolvable(e)) => {
                tracing::info!("picture link: {e}");
                let host = url.host_str().unwrap_or_default();
                return Err(bad(format!(
                    "Couldn't find {host}. Check the link for a typo."
                )));
            }
            Err(e) => {
                tracing::info!("picture link {url}: {e:#}");
                return Err(bad(OWN_NETWORK));
            }
        }
        let got = fetch::get_bytes_by_type(&self.client, url, max_bytes)
            .await
            .map_err(|e| {
                tracing::info!("picture link {url}: {e:#}");
                bad(failed_download(what, &e))
            })?;
        if fetch::looks_blocked(got.status, "") {
            return Err(bad(BLOCKED));
        }
        if !got.status.is_success() {
            return Err(bad(format!(
                "Couldn't download {what}: it returned HTTP {}.",
                got.status.as_u16()
            )));
        }
        Ok(got)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://shop.example.com/printers/x1c?variant=2").unwrap()
    }

    fn found(html: &str) -> Option<String> {
        page_image(html, &base()).map(|u| u.to_string())
    }

    #[test]
    fn failed_downloads_in_words() {
        let redirect = anyhow::anyhow!("redirect to a private address")
            .context("error following redirect for url (https://shop.example.com/x)");
        assert_eq!(failed_download("the page", &redirect), OWN_NETWORK);
        let looping = anyhow::anyhow!("too many redirects");
        assert_eq!(
            failed_download("the picture", &looping),
            "Couldn't download the picture: it redirects too many times."
        );
        let other = anyhow::anyhow!("connection reset");
        assert!(failed_download("the page", &other).starts_with("Couldn't reach the page."));
    }

    #[test]
    fn og_image() {
        let html = r#"<html><head>
            <meta name="twitter:image" content="https://cdn.example.com/tw.jpg">
            <meta property="og:image" content="https://cdn.example.com/og.jpg">
        </head></html>"#;
        assert_eq!(
            found(html).as_deref(),
            Some("https://cdn.example.com/og.jpg")
        );
    }

    #[test]
    fn og_image_secure_url() {
        let html =
            r#"<meta property="og:image:secure_url" content="https://cdn.example.com/s.png">"#;
        assert_eq!(
            found(html).as_deref(),
            Some("https://cdn.example.com/s.png")
        );
    }

    #[test]
    fn twitter_image() {
        let html = r#"<meta name="twitter:image" content="https://cdn.example.com/tw.webp">"#;
        assert_eq!(
            found(html).as_deref(),
            Some("https://cdn.example.com/tw.webp")
        );
        let html = r#"<meta name="twitter:image:src" content="https://cdn.example.com/src.webp">"#;
        assert_eq!(
            found(html).as_deref(),
            Some("https://cdn.example.com/src.webp")
        );
    }

    #[test]
    fn json_ld_product_image() {
        let string = r#"<script type="application/ld+json">
            {"@type":"Product","name":"X1C","image":"https://cdn.example.com/p.jpg"}
        </script>"#;
        assert_eq!(
            found(string).as_deref(),
            Some("https://cdn.example.com/p.jpg")
        );
        let array = r#"<script type="application/ld+json">
            {"@graph":[{"@type":"WebPage"},{"@type":"Product","image":["/a.jpg","/b.jpg"]}]}
        </script>"#;
        assert_eq!(
            found(array).as_deref(),
            Some("https://shop.example.com/a.jpg")
        );
        let object = r#"<script type="application/ld+json">
            {"@type":"Product","image":{"@type":"ImageObject","url":"https://cdn.example.com/o.png"}}
        </script>"#;
        assert_eq!(
            found(object).as_deref(),
            Some("https://cdn.example.com/o.png")
        );
    }

    #[test]
    fn meta_tags_come_before_json_ld() {
        let html = r#"<script type="application/ld+json">
            {"@type":"Product","image":"https://cdn.example.com/ld.jpg"}
        </script><meta property="og:image" content="https://cdn.example.com/og.jpg">"#;
        assert_eq!(
            found(html).as_deref(),
            Some("https://cdn.example.com/og.jpg")
        );
    }

    #[test]
    fn relative_and_protocol_relative_links() {
        let html = r#"<meta property="og:image" content="/img/a.jpg">"#;
        assert_eq!(
            found(html).as_deref(),
            Some("https://shop.example.com/img/a.jpg")
        );
        let html = r#"<meta property="og:image" content="//cdn.example.com/x.jpg">"#;
        assert_eq!(
            found(html).as_deref(),
            Some("https://cdn.example.com/x.jpg")
        );
        let html = r#"<meta property="og:image" content="b.jpg">"#;
        assert_eq!(
            found(html).as_deref(),
            Some("https://shop.example.com/printers/b.jpg")
        );
    }

    #[test]
    fn kinds() {
        let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        let html: &[u8] = b"\n <!DOCTYPE html><html><head></head></html>";
        assert_eq!(kind_of(Some("image/png"), b"not really"), Kind::Image);
        assert_eq!(kind_of(Some("text/html"), b""), Kind::Page);
        for ct in [
            None,
            Some("application/octet-stream"),
            Some("binary/octet-stream"),
        ] {
            assert_eq!(kind_of(ct, png), Kind::Image);
            assert_eq!(kind_of(ct, html), Kind::Page);
            assert_eq!(kind_of(ct, b"%PDF-1.7"), Kind::Other);
        }
        assert_eq!(kind_of(Some("text/plain"), png), Kind::Other);
    }

    #[test]
    fn file_names() {
        let name = |s: &str| file_name(&Url::parse(s).unwrap());
        assert_eq!(
            name("https://cdn.example.com/a/x1c-front_2.png?w=800").as_deref(),
            Some("x1c-front_2.png")
        );
        assert_eq!(name("https://cdn.example.com/a/image"), None);
        assert_eq!(name("https://cdn.example.com/a/"), None);
        assert_eq!(name("https://cdn.example.com/a/My%20Printer.jpg"), None);
        assert_eq!(name("https://cdn.example.com/a/.png"), None);
    }

    #[test]
    fn no_picture() {
        assert_eq!(found("<html><head><title>X1C</title></head></html>"), None);
        assert_eq!(found(r#"<meta property="og:image" content="  ">"#), None);
        // Not a web address: the next tag is tried.
        let html = r#"<meta property="og:image" content="data:image/png;base64,AAAA">
            <meta name="twitter:image" content="https://cdn.example.com/tw.jpg">"#;
        assert_eq!(
            found(html).as_deref(),
            Some("https://cdn.example.com/tw.jpg")
        );
        assert_eq!(
            found(r#"<meta property="og:image" content="javascript:alert(1)">"#),
            None
        );
    }
}
