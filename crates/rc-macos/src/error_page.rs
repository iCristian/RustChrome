//! The local page shown when a navigation fails.

use crate::language::tr;

/// Its address. No page can open it, and no site shares its origin.
pub const ADDRESS: &str = "rustchrome-error://page/";

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Cancelled loads and loads WebKit turned into downloads are not failures.
pub fn is_failure(domain: &str, code: isize) -> bool {
    !matches!(
        (domain, code),
        ("NSURLErrorDomain", -999) | ("WebKitErrorDomain", 102)
    )
}

pub fn html(url: &str, reason: &str) -> String {
    let link = if crate::navigation::is_web(url) {
        format!(
            r#"<p><a href="{}">{}</a></p>"#,
            escape(url),
            escape(tr("Try again"))
        )
    } else {
        String::new()
    };
    format!(
        r#"<!doctype html><html lang="{}"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>{}</title><style>
:root{{color-scheme:light dark}}
body{{font:15px -apple-system,sans-serif;max-width:34em;margin:20vh auto 0;padding:0 2em;text-align:center}}
h1{{font-size:22px;font-weight:600}}
p{{overflow-wrap:anywhere;opacity:.75}}
</style></head><body><h1>{}</h1>
<p>{}</p><p>{}</p>{link}</body></html>"#,
        crate::language::current().code(),
        escape(tr("Page not available")),
        escape(tr("RustChrome can’t open this page")),
        escape(reason),
        escape(url),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_text_cannot_inject_markup() {
        let page = html(
            "https://example.com/\"><script>x</script>",
            "<b>reason</b> & 'more'",
        );
        assert!(!page.contains("<script>"));
        assert!(!page.contains("<b>"));
        assert!(page.contains("&lt;b&gt;reason&lt;/b&gt; &amp; &#39;more&#39;"));
    }

    #[test]
    fn only_web_addresses_get_a_retry_link() {
        assert!(html("https://example.com/", "x").contains("Try again"));
        assert!(!html("javascript:alert(1)", "x").contains("Try again"));
    }

    #[test]
    fn cancellation_and_downloads_are_not_failures() {
        assert!(!is_failure("NSURLErrorDomain", -999));
        assert!(!is_failure("WebKitErrorDomain", 102));
        assert!(is_failure("NSURLErrorDomain", -1003));
    }
}
