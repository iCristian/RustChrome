//! Turns the shared filter lists into WebKit content rules. WebKit applies them
//! in its own processes before a request leaves, unlike the script the GTK
//! shell injects, so images and scripts written in the page's HTML count too.

use rc_core::filter::{CosmeticRule, SiteShield};
use serde_json::{json, Value};

pub struct Sources<'a> {
    pub hosts: &'a [String],
    pub cosmetics: &'a [CosmeticRule],
    pub third_party_cookies: bool,
    pub shields: &'a [SiteShield],
}

/// Everything a page loads. Not "popup": a link to a tracking company's own site
/// must still open in a new tab.
const CONTENT: [&str; 8] = [
    "document",
    "image",
    "style-sheet",
    "script",
    "font",
    "raw",
    "svg-document",
    "media",
];

/// Hosts WebKit can name in a rule. IPv6 addresses are not among them.
pub fn plain_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-._".contains(&b))
}

/// WebKit's spelling for "this domain and everything below it".
fn domains(hosts: impl IntoIterator<Item = String>) -> Vec<String> {
    hosts
        .into_iter()
        .map(|host| host.to_ascii_lowercase())
        .filter(|host| plain_host(host))
        .map(|host| format!("*{host}"))
        .collect()
}

/// With `only_on`, rules that already name domains are left out: WebKit accepts one
/// domain condition per rule.
fn protections(sources: &Sources, only_on: Option<&str>) -> Vec<Value> {
    let mut rules = Vec::new();
    let mut add = |mut trigger: Value, action: Value| {
        if let Some(sites) = only_on {
            if trigger.get("if-domain").is_some() || trigger.get("unless-domain").is_some() {
                return;
            }
            trigger["if-domain"] = json!([sites]);
        }
        rules.push(json!({"trigger": trigger, "action": action}));
    };
    for host in sources.hosts.iter().filter(|host| plain_host(host)) {
        let host = host.replace('.', "\\.");
        add(
            json!({
                "url-filter": format!("^[^:]+://+([^/:]+\\.)?{host}[/:]"),
                "load-type": ["third-party"],
                "resource-type": CONTENT,
            }),
            json!({"type": "block"}),
        );
    }
    for rule in sources.cosmetics.iter().filter(|rule| !rule.exception) {
        let exceptions: Vec<_> = sources
            .cosmetics
            .iter()
            .filter(|other| other.exception && other.selector == rule.selector)
            .collect();
        if exceptions.iter().any(|other| other.domains.is_empty()) {
            continue;
        }
        let mut trigger = json!({"url-filter": ".*"});
        let except = domains(exceptions.iter().flat_map(|other| other.domains.clone()));
        if !rule.domains.is_empty() {
            let mut only = domains(rule.domains.clone());
            only.retain(|domain| !except.contains(domain));
            if only.is_empty() {
                continue;
            }
            trigger["if-domain"] = json!(only);
        } else if !except.is_empty() {
            trigger["unless-domain"] = json!(except);
        }
        add(
            trigger,
            json!({"type": "css-display-none", "selector": rule.selector}),
        );
    }
    if sources.third_party_cookies {
        add(
            json!({"url-filter": ".*", "load-type": ["third-party"]}),
            json!({"type": "block-cookies"}),
        );
    }
    rules
}

/// The rule list as JSON, or `None` when there is nothing to enforce.
pub fn build(sources: &Sources) -> Option<String> {
    let mut rules = protections(sources, None);
    if rules.is_empty() {
        return None;
    }
    // The most specific host wins, so parents come before their subdomains.
    let mut shields: Vec<_> = sources.shields.iter().collect();
    shields.sort_by_key(|shield| shield.host.len());
    for shield in shields {
        for site in domains([shield.host.clone()]) {
            if shield.enabled {
                rules.extend(protections(sources, Some(&site)));
            } else {
                rules.push(json!({
                    "trigger": {"url-filter": ".*", "if-domain": [site]},
                    "action": {"type": "ignore-previous-rules"},
                }));
            }
        }
    }
    Some(Value::Array(rules).to_string())
}

/// Turn protection for `host` and its subdomains on or off.
pub fn set_shield(shields: &mut Vec<SiteShield>, host: &str, on: bool) {
    shields.retain(|shield| shield.host != host);
    // Turned back on, a site needs an entry only below a domain that is off.
    if rc_core::filter::shield_enabled(shields, host, true) != on {
        shields.push(SiteShield {
            host: host.to_owned(),
            enabled: on,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(sources: &Sources) -> Vec<Value> {
        serde_json::from_str(&build(sources).unwrap()).unwrap()
    }

    const NOTHING: Sources = Sources {
        hosts: &[],
        cosmetics: &[],
        third_party_cookies: false,
        shields: &[],
    };

    fn shield(host: &str, enabled: bool) -> SiteShield {
        SiteShield {
            host: host.into(),
            enabled,
        }
    }

    #[test]
    fn nothing_enabled_means_no_list() {
        assert_eq!(build(&NOTHING), None);
    }

    #[test]
    fn blocks_a_host_only_as_a_third_party() {
        let hosts = ["track.example".to_string(), "bad host*".to_string()];
        let rules = rules(&Sources {
            hosts: &hosts,
            ..NOTHING
        });
        assert_eq!(rules.len(), 1, "malformed hosts are skipped");
        assert_eq!(rules[0]["trigger"]["load-type"][0], "third-party");
        assert_eq!(
            rules[0]["trigger"]["url-filter"],
            "^[^:]+://+([^/:]+\\.)?track\\.example[/:]"
        );
    }

    #[test]
    fn a_shield_that_is_off_comes_after_the_rules_it_cancels() {
        let shields = [
            shield("x.pay.site.example", false),
            shield("site.example", false),
            shield("pay.site.example", true),
        ];
        let rules = rules(&Sources {
            third_party_cookies: true,
            shields: &shields,
            ..NOTHING
        });
        let kinds: Vec<_> = rules
            .iter()
            .map(|r| r["action"]["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                "block-cookies",
                "ignore-previous-rules",
                "block-cookies",
                "ignore-previous-rules"
            ]
        );
        assert_eq!(rules[1]["trigger"]["if-domain"][0], "*site.example");
        assert_eq!(rules[2]["trigger"]["if-domain"][0], "*pay.site.example");
        assert_eq!(rules[3]["trigger"]["if-domain"][0], "*x.pay.site.example");
    }

    #[test]
    fn shields_toggle_without_leaving_entries_behind() {
        let mut shields = Vec::new();
        set_shield(&mut shields, "site.example", false);
        assert_eq!(shields, [shield("site.example", false)]);
        set_shield(&mut shields, "pay.site.example", true);
        assert_eq!(shields[1], shield("pay.site.example", true));
        set_shield(&mut shields, "pay.site.example", false);
        set_shield(&mut shields, "site.example", true);
        assert!(shields.is_empty());
    }

    #[test]
    fn cosmetic_exceptions_are_respected() {
        let rule = |domains: &[&str], selector: &str, exception| CosmeticRule {
            domains: domains.iter().map(|d| d.to_string()).collect(),
            selector: selector.into(),
            exception,
        };
        let cosmetics = [
            rule(&[], ".ad", false),
            rule(&["ok.example"], ".ad", true),
            rule(&[], ".gone", false),
            rule(&[], ".gone", true),
        ];
        let rules = rules(&Sources {
            cosmetics: &cosmetics,
            ..NOTHING
        });
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0]["trigger"]["unless-domain"][0], "*ok.example");
    }
}
