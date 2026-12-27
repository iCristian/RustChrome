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

pub fn address(input: &str, engine: &str) -> Option<String> {
    let url = rc_core::normalize(input, engine);
    allowed(&url).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
