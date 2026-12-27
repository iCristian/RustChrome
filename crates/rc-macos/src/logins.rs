//! Which pages may save or receive a password. No storage here: secrets live in
//! the macOS Keychain (`macos/keychain.rs`).

use url::{Host, Url};

/// The exact site a login belongs to: scheme, host and port. A password saved
/// for one is never offered to another, not even to a subdomain.
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    pub https: bool,
    pub host: String,
    pub port: u16,
}

impl Origin {
    /// `None` when the page could be read or changed on the way: only HTTPS and
    /// this computer's own servers count as safe.
    pub fn of(url: &str) -> Option<Self> {
        let url = Url::parse(url).ok()?;
        let local = match url.host()? {
            Host::Domain(name) => name == "localhost" || name.ends_with(".localhost"),
            Host::Ipv4(address) => address.is_loopback(),
            Host::Ipv6(address) => address.is_loopback(),
        };
        let https = url.scheme() == "https";
        if !https && !(url.scheme() == "http" && local) {
            return None;
        }
        Some(Self {
            https,
            host: url.host_str()?.to_owned(),
            port: url.port_or_known_default()?,
        })
    }

    /// Compare with a script message's `WKSecurityOrigin`, where port 0 means the
    /// scheme's default.
    pub fn matches(&self, scheme: &str, host: &str, port: isize) -> bool {
        let port = match port {
            0 if self.https => 443,
            0 => 80,
            port => port,
        };
        (scheme == "https") == self.https
            && (self.https || scheme == "http")
            && host == self.host
            && u16::try_from(port) == Ok(self.port)
    }

    pub fn default_port(&self) -> bool {
        self.port == if self.https { 443 } else { 80 }
    }
}

/// Written like JavaScript's `location.origin`, which the fill script compares.
impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let scheme = if self.https { "https" } else { "http" };
        write!(f, "{scheme}://{}", self.host)?;
        if !self.default_port() {
            write!(f, ":{}", self.port)?;
        }
        Ok(())
    }
}

/// A page decides what it sends, so refuse anything that is not a plausible login.
pub fn plausible(user: &str, password: &str) -> bool {
    let clean = |value: &str| !value.contains(['\0', '\n', '\r']);
    !password.is_empty()
        && password.len() <= 1024
        && user.len() <= 320
        && clean(user)
        && clean(password)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_secure_or_local_pages_have_an_origin() {
        assert_eq!(
            Origin::of("https://a.example/login?x=1")
                .unwrap()
                .to_string(),
            "https://a.example"
        );
        assert_eq!(
            Origin::of("https://a.example:8443/").unwrap().to_string(),
            "https://a.example:8443"
        );
        assert!(Origin::of("http://127.0.0.1:8000/").is_some());
        assert!(Origin::of("http://localhost/").is_some());
        for url in [
            "http://a.example/",
            "http://localhost.evil.example/",
            "http://127.0.0.1.evil.example/",
            "about:blank",
            "data:text/html,x",
            "file:///tmp/x",
        ] {
            assert_eq!(Origin::of(url), None, "{url}");
        }
    }

    #[test]
    fn look_alikes_and_neighbours_are_different_origins() {
        let site = Origin::of("https://a.example/").unwrap();
        for url in [
            "https://www.a.example/",
            "https://a.example.evil.example/",
            "https://a.example@evil.example/",
            "https://a.example:444/",
            "https://xn--80ak6aa92e.com/",
        ] {
            assert_ne!(Origin::of(url), Some(site.clone()), "{url}");
        }
        assert!(site.matches("https", "a.example", 0));
        assert!(site.matches("https", "a.example", 443));
        assert!(!site.matches("http", "a.example", 0));
        assert!(!site.matches("https", "b.example", 0));
        assert!(!site.matches("https", "a.example", 8443));
    }

    #[test]
    fn refuses_implausible_logins() {
        assert!(plausible("me@example.com", "correct horse"));
        assert!(plausible("", "secret"));
        assert!(!plausible("me", ""));
        assert!(!plausible("me", "two\nlines"));
        assert!(!plausible(&"x".repeat(400), "secret"));
        assert!(!plausible("me", &"x".repeat(2000)));
    }
}
