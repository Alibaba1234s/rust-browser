use std::net::{Ipv4Addr, Ipv6Addr};
use url::Url;

use crate::settings::SearchEngine;

const EXPLICIT_SCHEMES: &[&str] = &[
    "rust://",
    "http://",
    "https://",
    "file://",
    "about:",
    "data:",
    "blob:",
    "view-source:",
];

pub fn is_internal_url(url: &str) -> bool {
    url.trim().to_ascii_lowercase().starts_with("rust://")
}

pub fn resolve_omnibox_input(raw: &str, engine: SearchEngine) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "rust://newtab".to_string();
    }

    let lower = trimmed.to_ascii_lowercase();
    if EXPLICIT_SCHEMES.iter().any(|s| lower.starts_with(s)) {
        return trimmed.to_string();
    }

    if !trimmed.chars().any(char::is_whitespace) {
        let authority_end = trimmed.find(['/', '?', '#']).unwrap_or(trimmed.len());
        let authority = &trimmed[..authority_end];

        if is_bracketed_ipv6_authority(authority) {
            return format!("http://{trimmed}");
        }

        let (host, has_valid_port) = split_host_and_port(authority);
        if has_valid_port {
            if host.eq_ignore_ascii_case("localhost") || host.parse::<Ipv4Addr>().is_ok() {
                return format!("http://{trimmed}");
            }
            if is_domain_like(host) {
                return format!("https://{trimmed}");
            }
        }
    }

    build_search_url(trimmed, engine)
}

fn split_host_and_port(authority: &str) -> (&str, bool) {
    match authority.rsplit_once(':') {
        Some((host, port_str)) if !host.is_empty() && !host.contains(':') => {
            (host, port_str.parse::<u16>().is_ok())
        }
        Some(_) => (authority, false),
        None => (authority, true),
    }
}

fn is_bracketed_ipv6_authority(authority: &str) -> bool {
    if !authority.starts_with('[') {
        return false;
    }
    let Some(close_idx) = authority.find(']') else {
        return false;
    };
    let ip_part = &authority[1..close_idx];
    if ip_part.parse::<Ipv6Addr>().is_err() {
        return false;
    }
    let rest = &authority[close_idx + 1..];
    rest.is_empty()
        || rest
            .strip_prefix(':')
            .is_some_and(|port| port.parse::<u16>().is_ok())
}

fn is_domain_like(host: &str) -> bool {
    if !host.contains('.') || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let valid_labels = labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    });
    if !valid_labels {
        return false;
    }
    let tld = labels[labels.len() - 1];
    (tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()))
        || (tld.len() > 4 && tld.to_ascii_lowercase().starts_with("xn--"))
}

fn build_search_url(query: &str, engine: SearchEngine) -> String {
    let (base, param) = match engine {
        SearchEngine::Google => ("https://www.google.com/search", "q"),
        SearchEngine::DuckDuckGo => ("https://duckduckgo.com/", "q"),
        SearchEngine::Bing => ("https://www.bing.com/search", "q"),
        SearchEngine::Yandex => ("https://yandex.com/search/", "text"),
    };
    Url::parse_with_params(base, &[(param, query)])
        .map(|u| u.to_string())
        .unwrap_or_else(|_| format!("{base}?{param}={query}"))
}
