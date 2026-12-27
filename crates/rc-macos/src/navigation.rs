use url::Url;

pub fn is_web(url: &str) -> bool {
    Url::parse(url)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
}

pub fn allowed(url: &str) -> bool {
    match Url::parse(url) {
        Ok(url) => match url.scheme() {
            "http" | "https" => url.host_str().is_some(),
            "about" => url.as_str() == "about:blank",
            _ => false,
        },
        Err(_) => false,
    }
}

/// Frames inside a page may also hold content the page made itself.
pub fn allowed_in_frame(url: &str) -> bool {
    allowed(url)
        || Url::parse(url).is_ok_and(|url| match url.scheme() {
            "blob" | "data" => true,
            "about" => url.path() == "srcdoc",
            _ => false,
        })
}

pub fn address(input: &str, engine: &str) -> Option<String> {
    let url = rc_core::normalize(input, engine);
    allowed(&url).then_some(url)
}

/// What the address field shows while it is not being edited: the address without
/// its scheme or credentials, after a warning if the connection is not encrypted.
pub fn omnibox(url: &str) -> String {
    let shown = display(url);
    match Url::parse(url) {
        Ok(parsed) if parsed.host_str().is_some() => {
            let query = parsed.query().map(|q| format!("?{q}")).unwrap_or_default();
            let rest = format!("{}{query}", parsed.path());
            if rest == "/" {
                shown
            } else {
                shown + &rest
            }
        }
        _ => shown,
    }
}

/// The host, with a warning when the connection is not encrypted.
pub fn display(url: &str) -> String {
    let Ok(parsed) = Url::parse(url) else {
        return url.to_owned();
    };
    let Some(host) = parsed.host_str() else {
        return if parsed.as_str() == "about:blank" {
            String::new()
        } else {
            url.to_owned()
        };
    };
    let host = match parsed.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    if parsed.scheme() == "https" {
        host
    } else {
        crate::language::say!("Not Secure — {}", host)
    }
}

/// Whether two web addresses have the same scheme, host and port.
pub fn same_origin(a: &str, b: &str) -> bool {
    match (url::Url::parse(a), url::Url::parse(b)) {
        (Ok(a), Ok(b)) => a.origin().is_tuple() && a.origin() == b.origin(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_compare_scheme_host_and_port() {
        assert!(same_origin(
            "https://a.example/x",
            "https://a.example:443/y?z"
        ));
        for other in [
            "http://a.example/",
            "https://b.a.example/",
            "https://a.example:8443/",
            "",
        ] {
            assert!(!same_origin("https://a.example/", other), "{other}");
        }
        assert!(!same_origin("about:blank", "about:blank"));
    }

    #[test]
    fn addresses_use_shared_omnibox_rules() {
        assert_eq!(
            address("example.com", "ddg").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            address("rust browser", "ddg").as_deref(),
            Some("https://duckduckgo.com/?q=rust%20browser")
        );
        assert_eq!(address("", "ddg"), None);
        assert_eq!(address("file:///tmp/test", "ddg"), None);
    }

    #[test]
    fn only_web_urls_and_blank_are_allowed() {
        assert!(allowed("https://example.com/path"));
        assert!(allowed("http://localhost:8080"));
        assert!(allowed("about:blank"));
        assert!(!allowed("javascript:alert(1)"));
        assert!(!allowed("file:///tmp/test"));
        assert!(!allowed("data:text/html,hi"));
        assert!(!allowed("https:///"));
        assert!(is_web("https://example.com"));
        assert!(!is_web("about:blank"));
    }

    #[test]
    fn frames_may_hold_inline_content_but_not_local_files() {
        for url in [
            "about:srcdoc",
            "blob:https://a.example/1",
            "data:text/html,x",
        ] {
            assert!(allowed_in_frame(url) && !allowed(url), "{url}");
        }
        assert!(allowed_in_frame("https://a.example/"));
        assert!(!allowed_in_frame("file:///etc/passwd"));
        assert!(!allowed_in_frame("about:config"));
    }

    #[test]
    fn idle_address_shows_the_real_host_and_flags_plain_http() {
        assert_eq!(display("https://example.com/a?b=c"), "example.com");
        assert_eq!(
            display("http://localhost:8080/x"),
            "Not Secure — localhost:8080"
        );
        // Credentials must not be able to pose as the host.
        assert_eq!(
            display("https://bank.example@evil.example/"),
            "evil.example"
        );
        assert_eq!(display("about:blank"), "");
        assert_eq!(omnibox("https://example.com/"), "example.com");
        assert_eq!(omnibox("https://example.com/a?b=c#d"), "example.com/a?b=c");
        assert_eq!(
            omnibox("https://bank.example@evil.example/x"),
            "evil.example/x"
        );
    }
}
