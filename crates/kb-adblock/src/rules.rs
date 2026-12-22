use std::collections::HashSet;
use std::sync::OnceLock;

/// Built-in high-impact global and regional ad network and tracker domains.
/// All entries must be lowercase, without scheme, port, path, or leading `www.`.
pub const BUILTIN_DOMAINS: &[&str] = &[
    // Google / YouTube ad & analytics infrastructure
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "google-analytics.com",
    "googletagmanager.com",
    "adservice.google.com",
    "analytics.google.com",
    "app-measurement.com",
    "2mdn.net",
    "pagead2.googlesyndication.com",
    "tpc.googlesyndication.com",
    // Major programmatic ad exchanges & DSPs/SSPs
    "adnxs.com",
    "taboola.com",
    "outbrain.com",
    "criteo.com",
    "criteo.net",
    "pubmatic.com",
    "rubiconproject.com",
    "openx.net",
    "casalemedia.com",
    "adsrvr.org",
    "thetradedesk.com",
    "bidswitch.net",
    "smartadserver.com",
    "sascdn.com",
    "teads.tv",
    "yieldmo.com",
    "sharethrough.com",
    "33across.com",
    "indexww.com",
    "lijit.com",
    "spotxchange.com",
    "triplelift.com",
    "contextweb.com",
    "conversantmedia.com",
    "mediamath.com",
    "iponweb.com",
    "kargo.com",
    "sonobi.com",
    "springserve.com",
    "stackadapt.com",
    "rtbhouse.com",
    "adform.net",
    "adroll.com",
    "advertising.com",
    "undertone.com",
    "tribalfusion.com",
    "tremorhub.com",
    "innovid.com",
    "flashtalking.com",
    "sizmek.com",
    "serving-sys.com",
    "turn.com",
    "zemanta.com",
    "verizonmedia.com",
    "ads.yahoo.com",
    "gemini.yahoo.com",
    "adtechus.com",
    "adtech.de",
    // Telemetry, analytics, session replay & DMPs
    "scorecardresearch.com",
    "quantserve.com",
    "quantcount.com",
    "hotjar.com",
    "mixpanel.com",
    "mxpnl.com",
    "segment.io",
    "segment.com",
    "amplitude.com",
    "clarity.ms",
    "bat.bing.com",
    "chartbeat.com",
    "parsely.com",
    "pendo.io",
    "fullstory.com",
    "heapanalytics.com",
    "kissmetrics.com",
    "optimizely.com",
    "clicktale.net",
    "crazyegg.com",
    "mouseflow.com",
    "inspectlet.com",
    "omtrdc.net",
    "demdex.net",
    "bluekai.com",
    "krxd.net",
    "liveramp.com",
    "rlcdn.com",
    "lotame.com",
    "eyeota.net",
    "tapad.com",
    "imrworldwide.com",
    "nielsen.com",
    "tiqcdn.com",
    "newrelic.com",
    // Social trackers & ad pixels
    "connect.facebook.net",
    "pixel.facebook.com",
    "an.facebook.com",
    "ads.twitter.com",
    "ads-twitter.com",
    "analytics.tiktok.com",
    "ads.linkedin.com",
    "px.ads.linkedin.com",
    "snap.licdn.com",
    "sc-static.net",
    "tr.snapchat.com",
    "ct.pinterest.com",
    "ads.pinterest.com",
    "ads.reddit.com",
    "alb.reddit.com",
    "pixel-config.reddit.com",
    // Commerce, mobile attribution & verification
    "amazon-adsystem.com",
    "moatads.com",
    "doubleverify.com",
    "integralads.com",
    "iasds01.com",
    "adjust.com",
    "appsflyer.com",
    "branch.io",
    "kochava.com",
    "singular.net",
    "tenjin.com",
    // Pop-ups, native & mobile ad networks
    "popads.net",
    "popcash.net",
    "propellerads.com",
    "exoclick.com",
    "mgid.com",
    "revcontent.com",
    "zedo.com",
    "adcolony.com",
    "unityads.unity3d.com",
    "applovin.com",
    "vungle.com",
    "chartboost.com",
    "inmobi.com",
    "mopub.com",
    // Publisher ad management & affiliate/monetization
    "mediavine.com",
    "adthrive.com",
    "ezoic.net",
    "pub.network",
    "skimresources.com",
    "everesttech.net",
    "dotomi.com",
    "liveintent.com",
    // Regional (CIS / TR / EU) ad & tracking networks
    "mc.yandex.ru",
    "an.yandex.ru",
    "ads.yandex.ru",
    "ad.mail.ru",
    "reklamstore.com",
    "admatic.com.tr",
    "virgul.com",
    "gemius.pl",
    "medyanet.com.tr",
    "admost.com",
    "mynetads.com",
];

/// Subresource path/query substrings indicating first-party ad/tracking endpoints.
/// Checked against lowercased `path[?query]`.
pub const SUBRESOURCE_PATH_PATTERNS: &[&str] = &[
    "/api/stats/ads",
    "/api/stats/atr",
    "/ad_data_204",
    "/pagead/",
    "/ptracking",
    "/get_midroll_info",
    "youtubei/v1/log_event",
    "/adserver/",
    "/ads/banner",
    "/adsense/",
    "/adservice/",
    "/pcs/activeview",
    "doubleclick.net",
    "googlesyndication.com",
];

/// Host + path-prefix pairs for portals whose root domain must remain reachable
/// while specific ad paths are blocked (e.g. `yandex.ru/ads`).
pub const HOST_PATH_PREFIX_RULES: &[(&str, &str)] = &[("yandex.ru", "/ads")];

static BUILTIN_DOMAIN_SET: OnceLock<HashSet<&'static str>> = OnceLock::new();

/// Returns the cached `HashSet` of built-in ad and tracker domains.
pub fn builtin_domain_set() -> &'static HashSet<&'static str> {
    BUILTIN_DOMAIN_SET.get_or_init(|| BUILTIN_DOMAINS.iter().copied().collect())
}

/// Generic CSS selector list for cosmetic ad element hiding.
pub const GENERIC_COSMETIC_CSS: &str = "\
ins.adsbygoogle,\
[id^=\"google_ads_iframe\"],\
[id^=\"div-gpt-ad\"],\
.ad-banner,\
.ad-slot,\
.ad-container,\
.adsbygoogle,\
[data-ad-slot],\
iframe[src*=\"doubleclick.net\"],\
iframe[src*=\"googlesyndication.com\"]\
{display:none!important;}";

/// Additional CSS selector list for YouTube promoted/companion ad slots.
pub const YOUTUBE_COSMETIC_CSS: &str = "\
ytd-ad-slot-renderer,\
ytd-banner-promo-renderer,\
ytd-promoted-sparkles-web-renderer,\
ytd-display-ad-renderer,\
ytd-companion-slot-renderer,\
ytd-in-feed-ad-layout-renderer,\
ytd-player-legacy-desktop-watch-ads-renderer,\
#masthead-ad,\
#player-ads,\
.ytp-ad-overlay-container,\
.ytp-ad-message-container\
{display:none!important;}";
