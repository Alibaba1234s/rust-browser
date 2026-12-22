pub mod rules;

use std::borrow::Borrow;
use std::collections::HashSet;
use std::hash::Hash;

use url::Url;

use crate::rules::{
    builtin_domain_set, GENERIC_COSMETIC_CSS, HOST_PATH_PREFIX_RULES, SUBRESOURCE_PATH_PATTERNS,
    YOUTUBE_COSMETIC_CSS,
};

/// Network-level ad/tracker blocker and cosmetic/YouTube filter engine.
#[derive(Debug, Clone)]
pub struct AdblockEngine {
    enabled: bool,
    whitelist: HashSet<String>,
    custom_domains: HashSet<String>,
}

impl AdblockEngine {
    /// Creates a new `AdblockEngine` with the given toggle state, whitelisted hosts,
    /// and custom blocked domains.
    pub fn new(enabled: bool, whitelist: &[String], custom_domains: &[String]) -> Self {
        Self {
            enabled,
            whitelist: normalize_domain_list(whitelist),
            custom_domains: normalize_domain_list(custom_domains),
        }
    }

    /// Returns whether adblocking is globally enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enables or disables adblocking globally.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Adds or removes a site host from the per-site whitelist.
    pub fn set_site_whitelisted(&mut self, host: &str, whitelisted: bool) {
        let Some(norm) = normalize_host(host) else {
            return;
        };
        if whitelisted {
            self.whitelist.insert(norm);
        } else {
            self.whitelist.remove(&norm);
        }
    }

    /// Returns `true` if the given host (or any parent domain) is whitelisted.
    pub fn is_site_whitelisted(&self, host: &str) -> bool {
        let Some(norm) = normalize_host(host) else {
            return false;
        };
        matches_domain_suffixes(&self.whitelist, &norm)
    }

    /// Replaces the custom blocked domain list.
    pub fn set_custom_domains(&mut self, domains: &[String]) {
        self.custom_domains = normalize_domain_list(domains);
    }

    /// Decides whether a network request should be blocked.
    ///
    /// Never blocks when disabled, during main-frame navigation (`is_main_frame == true`),
    /// or when the `page_url` host is whitelisted.
    pub fn should_block(&self, request_url: &str, page_url: &str, is_main_frame: bool) -> bool {
        if !self.enabled || is_main_frame {
            return false;
        }

        if let Some(page_host) = normalize_host(page_url) {
            if matches_domain_suffixes(&self.whitelist, &page_host) {
                return false;
            }
        }

        let Ok(parsed_req) = Url::parse(request_url) else {
            return false;
        };

        if !matches!(parsed_req.scheme(), "http" | "https" | "ws" | "wss") {
            return false;
        }

        let Some(raw_req_host) = parsed_req.host_str() else {
            return false;
        };
        let Some(req_host) = normalize_host_str(raw_req_host) else {
            return false;
        };

        if matches_domain_suffixes(builtin_domain_set(), &req_host)
            || matches_domain_suffixes(&self.custom_domains, &req_host)
        {
            return true;
        }

        let mut path_and_query = parsed_req.path().to_ascii_lowercase();
        if let Some(query) = parsed_req.query() {
            path_and_query.push('?');
            path_and_query.push_str(&query.to_ascii_lowercase());
        }

        if HOST_PATH_PREFIX_RULES
            .iter()
            .any(|(host, prefix)| req_host == *host && path_and_query.starts_with(prefix))
        {
            return true;
        }

        SUBRESOURCE_PATH_PATTERNS
            .iter()
            .any(|pattern| path_and_query.contains(pattern))
    }

    /// Returns a lightweight cosmetic-filtering JS snippet for `host`,
    /// or `None` if adblocking is disabled or the host is whitelisted.
    pub fn cosmetic_script_for_host(&self, host: &str) -> Option<String> {
        if !self.enabled {
            return None;
        }

        let norm_host = normalize_host(host)?;
        if matches_domain_suffixes(&self.whitelist, &norm_host) {
            return None;
        }
        let is_youtube = norm_host == "youtube.com" || norm_host.ends_with(".youtube.com");

        if is_youtube {
            Some(build_youtube_cosmetic_script())
        } else {
            Some(build_generic_cosmetic_script())
        }
    }
}

/// Normalizes a raw host or URL by stripping scheme, credentials, port, path/query/fragment,
/// trailing dots, and leading `www.`, and converting to lowercase.
pub fn normalize_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let parsed = if trimmed.contains("://") {
        let url = Url::parse(trimmed).ok()?;
        if !matches!(url.scheme(), "http" | "https" | "ws" | "wss") {
            return None;
        }
        url
    } else {
        Url::parse(&format!("http://{trimmed}")).ok()?
    };

    normalize_host_str(parsed.host_str()?)
}

/// Normalizes an already-extracted host string by trimming, lowercasing,
/// and stripping leading `www.` and trailing dots.
fn normalize_host_str(host: &str) -> Option<String> {
    let lower = host.trim().to_ascii_lowercase();
    let without_www = lower.strip_prefix("www.").unwrap_or(&lower);
    let cleaned = without_www.trim_end_matches('.');

    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

fn normalize_domain_list(items: &[String]) -> HashSet<String> {
    items.iter().filter_map(|s| normalize_host(s)).collect()
}

/// Checks `host` and every parent domain suffix in O(label_count) without regex overhead.
fn matches_domain_suffixes<S>(domains: &HashSet<S>, host: &str) -> bool
where
    S: Borrow<str> + Eq + Hash,
{
    let mut candidate = host;
    loop {
        if domains.contains(candidate) {
            return true;
        }
        match candidate.find('.') {
            Some(dot_idx) => candidate = &candidate[dot_idx + 1..],
            None => return false,
        }
    }
}

fn wrap_cosmetic_script(css: &str, extra_body: &str) -> String {
    format!(
        "(function(){{\
            if(window.__kbAdblockInstalled)return;\
            var root=document.head||document.documentElement;\
            if(!root)return;\
            window.__kbAdblockInstalled=true;\
            var s=document.createElement('style');\
            s.id='kb-adblock-style';\
            s.textContent={css:?};\
            root.appendChild(s);\
            {extra_body}\
        }})();",
    )
}

fn build_generic_cosmetic_script() -> String {
    wrap_cosmetic_script(GENERIC_COSMETIC_CSS, "")
}

fn build_youtube_cosmetic_script() -> String {
    let combined_css = format!("{GENERIC_COSMETIC_CSS}{YOUTUBE_COSMETIC_CSS}");
    let yt_loop = "\
        var accelerated=false;\
        var prevMuted=null;\
        function tick(){\
            var player=document.querySelector('#movie_player,.html5-video-player');\
            var isAd=!!(player&&(player.classList.contains('ad-showing')||player.classList.contains('ad-interrupting')));\
            var skip=document.querySelector('.ytp-skip-ad-button,.ytp-ad-skip-button,.ytp-ad-skip-button-modern,.ytp-skip-ad-button-modern');\
            if(skip){skip.click();}\
            if(player){\
                var v=player.querySelector('video');\
                if(v){\
                    if(isAd){\
                        if(prevMuted===null){prevMuted=v.muted;}\
                        v.muted=true;\
                        if(Number.isFinite(v.duration)&&v.duration>0){\
                            try{v.playbackRate=16;accelerated=true;}catch(_){}\
                        }\
                    }else if(accelerated||prevMuted!==null){\
                        if(accelerated){try{v.playbackRate=1;}catch(_){}}\
                        if(prevMuted!==null){v.muted=prevMuted;}\
                        prevMuted=null;\
                        accelerated=false;\
                    }\
                }\
            }\
        }\
        setInterval(tick,350);";
    wrap_cosmetic_script(&combined_css, yt_loop)
}
