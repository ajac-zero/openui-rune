//! Host security policy governing model-authored URLs and image fetching.

use crate::assets;

/// What the host allows model output to do.
#[derive(Clone, Debug)]
pub struct Policy {
    /// URL hosts `@OpenUrl` and Markdown links may target (exact host match, HTTPS only).
    pub allowed_url_hosts: Vec<String>,
    /// URL hosts model-referenced images may be fetched from (exact
    /// host match, HTTPS only). Empty by default: no image host is
    /// fetched unless the host opts in.
    pub image_hosts: Vec<String>,
    /// Allow HTTP images from loopback hosts only (local fixtures and
    /// dev servers). Off by default; enabling it never allows
    /// non-loopback HTTP, `file:` URLs, or credential-bearing URLs.
    pub allow_loopback_images: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            allowed_url_hosts: vec!["www.burnthechat.com".into(), "burnthechat.com".into()],
            image_hosts: Vec::new(),
            allow_loopback_images: false,
        }
    }
}

impl Policy {
    /// Why this image URL may not be fetched, or `None` when the host
    /// policy allows it. Secret-free; safe to show in the UI.
    pub fn image_url_error(&self, url: &str) -> Option<String> {
        // Embedded `data:` image URIs fetch nothing: they are allowed
        // for a fixed image mediatype list under the same decoded-size
        // cap as remote images (strict base64 validation happens once
        // at decode, in `assets`). Everything else about `data:` —
        // and every non-image scheme below — stays refused.
        if url.len() >= 5 && url[..5].eq_ignore_ascii_case("data:") {
            return assets::data_uri_error(url).map(|why| format!("image URL refused ({why})"));
        }
        // Fail closed: an unparseable URL is refused, never allowed by
        // default. (Regression: `%%%CANARY…` once slipped through `?`.)
        let Ok(u) = url::Url::parse(url) else {
            return Some("image URL refused (invalid URL)".to_string());
        };
        let reject = |why: &str| Some(format!("image URL refused ({why})"));
        if !u.username().is_empty() || u.password().is_some() {
            return reject("credentials in URL");
        }
        let Some(host) = u.host_str().map(str::to_string) else {
            return reject("missing host");
        };
        match u.scheme() {
            "https" => {
                if self.image_hosts.iter().any(|h| h == &host) {
                    None
                } else {
                    reject("https host not allowlisted by host policy")
                }
            }
            "http" => {
                if self.allow_loopback_images && is_loopback_host(&host) {
                    None
                } else {
                    reject("http allowed only for loopback when host enables it")
                }
            }
            other => reject(&format!("unsupported scheme {other}")),
        }
    }

    /// Returns `true` when `url` is an HTTPS URL whose host matches
    /// [`Self::allowed_url_hosts`].
    pub fn url_allowed(&self, url: &str) -> bool {
        let Ok(u) = url::Url::parse(url) else {
            return false;
        };
        u.scheme() == "https"
            && u.host_str()
                .is_some_and(|h| self.allowed_url_hosts.iter().any(|a| a == h))
    }
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}
