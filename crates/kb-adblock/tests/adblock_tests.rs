use kb_adblock::{normalize_host, AdblockEngine};

#[test]
fn blocks_known_ad_and_tracker_subresources() {
    let engine = AdblockEngine::new(true, &[], &[]);

    assert!(engine.should_block(
        "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
        "https://example.com/article",
        false,
    ));
    assert!(engine.should_block(
        "https://www.google-analytics.com/g/collect",
        "https://example.com/",
        false,
    ));
    assert!(engine.should_block(
        "https://stats.g.doubleclick.net/pixel",
        "https://news.ycombinator.com/",
        false,
    ));
    assert!(engine.should_block(
        "https://www.youtube.com/api/stats/ads?foo=1",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        false,
    ));
}

#[test]
fn never_blocks_main_frame_or_whitelisted_page_or_when_disabled() {
    let mut engine = AdblockEngine::new(true, &["allowed.example.com".to_string()], &[]);

    // Main-frame navigation must never be blocked even if host is an ad domain.
    assert!(!engine.should_block(
        "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
        "https://pagead2.googlesyndication.com/",
        true,
    ));

    // Whitelisted page host must never have subresources blocked.
    assert!(!engine.should_block(
        "https://www.google-analytics.com/g/collect",
        "https://allowed.example.com/dashboard",
        false,
    ));

    // Normal first-party assets must not be blocked.
    assert!(!engine.should_block(
        "https://github.githubassets.com/app.js",
        "https://github.com/rust-lang/rust",
        false,
    ));

    // Disabled engine must never block anything.
    engine.set_enabled(false);
    assert!(!engine.is_enabled());
    assert!(!engine.should_block(
        "https://stats.g.doubleclick.net/pixel",
        "https://example.com/",
        false,
    ));
}

#[test]
fn custom_domain_and_cosmetic_script_respect_toggle() {
    let mut engine = AdblockEngine::new(true, &[], &["custom-tracker.test".to_string()]);

    assert!(engine.should_block(
        "https://sub.custom-tracker.test/beacon.js",
        "https://example.com/",
        false,
    ));

    engine.set_custom_domains(&["another-ad.test".to_string()]);
    assert!(!engine.should_block(
        "https://sub.custom-tracker.test/beacon.js",
        "https://example.com/",
        false,
    ));
    assert!(engine.should_block(
        "https://cdn.another-ad.test/ad.js",
        "https://example.com/",
        false,
    ));

    // Cosmetic script for YouTube when enabled and not whitelisted.
    let yt_script = engine.cosmetic_script_for_host("https://www.youtube.com/watch?v=1");
    assert!(yt_script.is_some());
    let script_text = yt_script.unwrap();
    assert!(script_text.contains("adsbygoogle"));
    assert!(
        script_text.contains("ytp-skip-ad-button") || script_text.contains("ytp-ad-skip-button")
    );

    // Whitelisting disables cosmetic script.
    engine.set_site_whitelisted("www.youtube.com", true);
    assert!(engine.is_site_whitelisted("youtube.com"));
    assert!(engine.cosmetic_script_for_host("youtube.com").is_none());

    // Un-whitelisting restores cosmetic script, disabling engine turns it off again.
    engine.set_site_whitelisted("youtube.com", false);
    assert!(!engine.is_site_whitelisted("youtube.com"));
    assert!(engine.cosmetic_script_for_host("youtube.com").is_some());

    engine.set_enabled(false);
    assert!(engine.cosmetic_script_for_host("youtube.com").is_none());
}

#[test]
fn normalize_host_strips_scheme_port_path_and_www() {
    assert_eq!(
        normalize_host("https://www.YouTube.com:443/watch?v=123"),
        Some("youtube.com".to_string())
    );
    assert_eq!(
        normalize_host("WWW.Example.ORG/path"),
        Some("example.org".to_string())
    );
    assert_eq!(
        normalize_host("sub.domain.co.uk:8080"),
        Some("sub.domain.co.uk".to_string())
    );
    assert_eq!(
        normalize_host("wss://www.socket.example.com/feed"),
        Some("socket.example.com".to_string())
    );
    assert_eq!(normalize_host("rust://settings"), None);
    assert_eq!(normalize_host("rust://newtab"), None);
    assert_eq!(normalize_host("file:///C:/index.html"), None);
    assert_eq!(normalize_host("ftp://example.com/file"), None);
    assert_eq!(normalize_host("   "), None);
    assert_eq!(normalize_host("www."), None);
}

#[test]
fn host_path_rules_and_builtin_rule_count() {
    let engine = AdblockEngine::new(true, &[], &[]);
    assert!(kb_adblock::rules::BUILTIN_DOMAINS.len() >= 80);

    // yandex.ru/ads is blocked as subresource while normal yandex.ru paths are not.
    assert!(engine.should_block(
        "https://yandex.ru/ads/system/context.js",
        "https://example.com/",
        false,
    ));
    assert!(!engine.should_block(
        "https://yandex.ru/search/?text=rust",
        "https://yandex.ru/",
        false,
    ));

    // Non-YouTube host gets generic cosmetic CSS without YouTube skipper loop.
    let generic = engine.cosmetic_script_for_host("example.com").unwrap();
    assert!(generic.contains("adsbygoogle"));
    assert!(!generic.contains("ytp-skip-ad-button"));
}

#[test]
fn cosmetic_script_guards_early_dom_and_restores_mute_state() {
    let mut engine = AdblockEngine::new(true, &["www.allowed.example.com".to_string()], &[]);

    // Whitelist normalized host matching works across www. and subdomain variants.
    assert!(!engine.should_block(
        "https://www.google-analytics.com/g/collect",
        "https://sub.allowed.example.com/page",
        false,
    ));

    // root guard must appear before __kbAdblockInstalled flag is set.
    let yt_script = engine.cosmetic_script_for_host("youtube.com").unwrap();
    let root_guard_idx = yt_script
        .find("if(!root)return;")
        .expect("missing root guard");
    let flag_set_idx = yt_script
        .find("window.__kbAdblockInstalled=true;")
        .expect("missing installed flag assignment");
    assert!(root_guard_idx < flag_set_idx);

    // Mute restore handles ads that finish before finite duration is available,
    // and playbackRate assignment is guarded with try/catch.
    assert!(yt_script.contains("else if(accelerated||prevMuted!==null)"));
    assert!(yt_script.contains("try{v.playbackRate=16;accelerated=true;}catch(_){}"));

    // Same root guard applies to generic cosmetic scripts.
    let generic = engine.cosmetic_script_for_host("example.com").unwrap();
    assert!(
        generic.find("if(!root)return;").unwrap()
            < generic.find("window.__kbAdblockInstalled=true;").unwrap()
    );

    engine.set_site_whitelisted("allowed.example.com", false);
    assert!(engine.should_block(
        "https://www.google-analytics.com/g/collect",
        "https://sub.allowed.example.com/page",
        false,
    ));
}

#[test]
fn narrowed_path_patterns_avoid_benign_false_positives() {
    let engine = AdblockEngine::new(true, &[], &[]);

    // Benign first-party paths merely mentioning the word must NOT be blocked.
    assert!(!engine.should_block(
        "https://example.com/docs/doubleclick-event-handler.js",
        "https://example.com/docs",
        false,
    ));
    assert!(!engine.should_block(
        "https://example.com/articles/googlesyndication-overview.json",
        "https://example.com/articles",
        false,
    ));

    // Embedded ad-network domain in proxy/query paths still gets blocked.
    assert!(engine.should_block(
        "https://example.com/proxy?target=https://ads.doubleclick.net/pixel",
        "https://example.com/",
        false,
    ));
    assert!(engine.should_block(
        "https://example.com/proxy?target=https://pagead2.googlesyndication.com/ad.js",
        "https://example.com/",
        false,
    ));
}
