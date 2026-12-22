use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use kb_core::omnibox::{is_internal_url, resolve_omnibox_input};
use kb_core::settings::{BrowserSettings, SearchEngine, TabLayout, ThemeMode};
use kb_core::store::{BrowserStore, DownloadItem};
use kb_core::tabs::{select_tabs_to_sleep, TabMeta};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("kb-core-{prefix}-{pid}-{nanos}-{seq}"));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn omnibox_resolves_urls_localhost_internal_and_queries() {
    assert_eq!(
        resolve_omnibox_input("rust://settings", SearchEngine::Google),
        "rust://settings"
    );
    assert!(is_internal_url("rust://settings"));
    assert!(!is_internal_url("https://example.com"));

    assert_eq!(
        resolve_omnibox_input("localhost:3000", SearchEngine::Google),
        "http://localhost:3000"
    );
    assert_eq!(
        resolve_omnibox_input("192.168.1.1", SearchEngine::Google),
        "http://192.168.1.1"
    );
    assert_eq!(
        resolve_omnibox_input("youtube.com", SearchEngine::Google),
        "https://youtube.com"
    );
    assert_eq!(
        resolve_omnibox_input("https://docs.rs/serde", SearchEngine::Google),
        "https://docs.rs/serde"
    );
    assert_eq!(
        resolve_omnibox_input("   ", SearchEngine::Google),
        "rust://newtab"
    );

    let google = resolve_omnibox_input("rust browser nedir", SearchEngine::Google);
    assert!(google.starts_with("https://www.google.com/search?q="));
    assert!(google.contains("rust") && google.contains("nedir"));

    let ddg = resolve_omnibox_input("rust browser nedir", SearchEngine::DuckDuckGo);
    assert!(ddg.starts_with("https://duckduckgo.com/?q="));

    let bing = resolve_omnibox_input("rust browser nedir", SearchEngine::Bing);
    assert!(bing.starts_with("https://www.bing.com/search?q="));

    let yandex = resolve_omnibox_input("rust browser nedir", SearchEngine::Yandex);
    assert!(yandex.starts_with("https://yandex.com/search/?text="));
}

#[test]
fn store_persists_bookmarks_history_and_recovers_from_corrupt_json() {
    let temp = TempDirGuard::new("store");
    let mut store = BrowserStore::load_or_default(&temp.path);

    // Defaults check
    assert_eq!(store.settings, BrowserSettings::default());
    assert!(store.settings.adblock_enabled);
    assert_eq!(store.settings.sleep_timeout_secs, 300);
    assert_eq!(store.settings.search_engine, SearchEngine::Google);
    assert_eq!(store.settings.theme, ThemeMode::Dark);
    assert_eq!(store.settings.tab_layout, TabLayout::Horizontal);
    assert!(store.settings.show_bookmarks_bar);
    assert!(store.settings.restore_session);

    // Bookmark toggle add/remove
    assert!(!store.is_bookmarked("https://rust-lang.org"));
    assert!(store.toggle_bookmark("https://rust-lang.org", "Rust"));
    assert!(store.is_bookmarked("https://rust-lang.org"));
    assert!(!store.toggle_bookmark("https://rust-lang.org", "Rust"));
    assert!(!store.is_bookmarked("https://rust-lang.org"));
    assert!(store.toggle_bookmark("https://example.com", "Example"));

    // History recording skips internal/about URLs, deduplicates, moves newest first
    store.record_visit("rust://settings", "Ayarlar");
    store.record_visit("about:blank", "Blank");
    store.record_visit("https://first.example", "First");
    store.record_visit("https://second.example", "Second");
    store.record_visit("https://first.example", "First Updated");

    assert_eq!(store.history.len(), 2);
    assert_eq!(store.history[0].url, "https://first.example");
    assert_eq!(store.history[0].title, "First Updated");
    assert_eq!(store.history[0].visit_count, 2);
    assert_eq!(store.history[1].url, "https://second.example");

    let results = store.search_history("first", 10);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].url, "https://first.example");

    // Downloads upsert & clear
    store.upsert_download(DownloadItem {
        id: "dl-1".into(),
        filename: "file.zip".into(),
        url: "https://example.com/file.zip".into(),
        save_path: "C:\\Downloads\\file.zip".into(),
        received_bytes: 50,
        total_bytes: 100,
        state: "in_progress".into(),
        started_at: 1000,
    });
    store.upsert_download(DownloadItem {
        id: "dl-1".into(),
        filename: "file.zip".into(),
        url: "https://example.com/file.zip".into(),
        save_path: "C:\\Downloads\\file.zip".into(),
        received_bytes: 100,
        total_bytes: 100,
        state: "completed".into(),
        started_at: 1000,
    });
    assert_eq!(store.downloads.len(), 1);
    assert_eq!(store.downloads[0].state, "completed");

    // Save and reload roundtrip
    store.settings.theme = ThemeMode::Light;
    store.save().expect("save store");

    let reloaded = BrowserStore::load_or_default(&temp.path);
    assert_eq!(reloaded.settings.theme, ThemeMode::Light);
    assert!(reloaded.is_bookmarked("https://example.com"));
    assert_eq!(reloaded.history.len(), 2);
    assert_eq!(reloaded.downloads.len(), 1);

    // Clear history and downloads
    let mut cleared = reloaded;
    cleared.clear_history();
    cleared.clear_downloads();
    assert!(cleared.history.is_empty());
    assert!(cleared.downloads.is_empty());

    // Recover gracefully from corrupt JSON
    fs::write(temp.path.join("state.json"), "{ not valid json !!!").expect("write corrupt json");
    let recovered = BrowserStore::load_or_default(&temp.path);
    assert_eq!(recovered.settings, BrowserSettings::default());
    assert!(recovered.bookmarks.is_empty());
    assert!(recovered.history.is_empty());

    // Partial JSON preserves defaults for omitted fields
    fs::write(
        temp.path.join("state.json"),
        r#"{ "settings": { "theme": "light" } }"#,
    )
    .expect("write partial json");
    let partial = BrowserStore::load_or_default(&temp.path);
    assert_eq!(partial.settings.theme, ThemeMode::Light);
    assert!(partial.settings.adblock_enabled);
    assert_eq!(partial.settings.sleep_timeout_secs, 300);

    // Default data dir ends with RustBrowser
    assert_eq!(
        BrowserStore::default_data_dir()
            .file_name()
            .and_then(|n| n.to_str()),
        Some("RustBrowser")
    );
}

#[test]
fn store_caps_history_at_2000_entries() {
    let temp = TempDirGuard::new("history-cap");
    let mut store = BrowserStore::load_or_default(&temp.path);

    for i in 0..2050 {
        store.record_visit(&format!("https://site-{i}.example"), &format!("Site {i}"));
    }

    assert_eq!(store.history.len(), 2000);
    assert_eq!(store.history[0].url, "https://site-2049.example");
    assert_eq!(store.history[1999].url, "https://site-50.example");
}

#[test]
fn tab_sleep_policy_skips_active_pinned_audible_and_internal_tabs() {
    let tabs = vec![
        TabMeta {
            id: 1,
            url: "https://active.example".into(),
            title: "Active".into(),
            pinned: false,
            audible: false,
            sleeping: false,
            last_active_secs: 0,
        },
        TabMeta {
            id: 2,
            url: "https://pinned.example".into(),
            title: "Pinned".into(),
            pinned: true,
            audible: false,
            sleeping: false,
            last_active_secs: 0,
        },
        TabMeta {
            id: 3,
            url: "https://audible.example".into(),
            title: "Audible".into(),
            pinned: false,
            audible: true,
            sleeping: false,
            last_active_secs: 0,
        },
        TabMeta {
            id: 4,
            url: "https://already-sleeping.example".into(),
            title: "Sleeping".into(),
            pinned: false,
            audible: false,
            sleeping: true,
            last_active_secs: 0,
        },
        TabMeta {
            id: 5,
            url: "rust://settings".into(),
            title: "Settings".into(),
            pinned: false,
            audible: false,
            sleeping: false,
            last_active_secs: 0,
        },
        TabMeta {
            id: 6,
            url: "https://recent.example".into(),
            title: "Recent".into(),
            pinned: false,
            audible: false,
            sleeping: false,
            last_active_secs: 800,
        },
        TabMeta {
            id: 7,
            url: "https://idle-https.example".into(),
            title: "Idle HTTPS".into(),
            pinned: false,
            audible: false,
            sleeping: false,
            last_active_secs: 700,
        },
        TabMeta {
            id: 8,
            url: "http://idle-http.example".into(),
            title: "Idle HTTP".into(),
            pinned: false,
            audible: false,
            sleeping: false,
            last_active_secs: 500,
        },
    ];

    let to_sleep = select_tabs_to_sleep(&tabs, 1, 1000, 300);
    assert_eq!(to_sleep, vec![7, 8]);

    let disabled = select_tabs_to_sleep(&tabs, 1, 1000, 0);
    assert!(disabled.is_empty());
}

#[test]
fn bookmarks_crud_folders_reorder_and_chrome_json_import_work() {
    let temp = TempDirGuard::new("bm-crud");
    let mut store = BrowserStore::load_or_default(&temp.path);

    let b1 = store.add_bookmark("https://google.com", "Google", "");
    let b2 = store.add_bookmark("https://github.com", "GitHub", "");
    let b3 = store.add_bookmark("https://youtube.com", "YouTube", "Medya");
    assert_eq!(store.bookmarks.len(), 3);
    assert_eq!(store.bookmark_folders(), vec!["Medya".to_string()]);

    assert!(store.update_bookmark(&b2.id, "GitHub Dev", "https://github.com/explore", ""));
    assert_eq!(store.bookmarks[1].title, "GitHub Dev");
    assert!(store.move_bookmark(&b2.id, -1));
    assert_eq!(store.bookmarks[0].id, b2.id);
    assert_eq!(store.bookmarks[1].id, b1.id);

    assert_eq!(store.rename_bookmark_folder("Medya", "Video"), 1);
    assert_eq!(store.bookmarks[2].folder, "Video");
    let html = store.export_bookmarks_html();
    assert!(html.contains("GitHub Dev"));
    assert!(html.contains("Video"));

    assert!(store.delete_bookmark(&b3.id));
    assert_eq!(store.bookmarks.len(), 2);

    // Chrome Bookmarks JSON parsing with nested folders
    let chrome_json = r#"{
      "roots": {
        "bookmark_bar": {
          "type": "folder",
          "children": [
            { "type": "url", "name": "Rust Lang", "url": "https://www.rust-lang.org", "date_added": "13350000000000000" },
            { "type": "folder", "name": "Araçlar", "children": [
              { "type": "url", "name": "Crates", "url": "https://crates.io", "date_added": "13350000000000000" }
            ]}
          ]
        }
      }
    }"#;
    let imported = kb_core::parse_chrome_bookmarks_json(chrome_json).unwrap();
    assert_eq!(imported.len(), 2);
    assert_eq!(imported[0].folder, "");
    assert_eq!(imported[1].folder, "Araçlar");
    assert!(imported[0].created_at > 1_600_000_000);
}
