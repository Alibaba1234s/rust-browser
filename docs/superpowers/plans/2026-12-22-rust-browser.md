# Rust Browser Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build **Rust Browser**, a low-RAM, fluid Windows desktop browser written in Rust with Chrome-like workflows, a toggleable network-level Rust ad/tracker blocker, automatic sleeping tabs, and Chrome Web Store `.crx` + unpacked extension loading.

**Architecture:** A Cargo workspace (`kb-core`, `kb-adblock`, `kb-crx`, `kb-app`) hosting a frameless Win32/DWM window (`tao`) and a **single shared WebView2 environment** (`webview2-com` + `windows 0.62`) so all tabs share one Chromium browser process. A lightweight chrome UI WebView handles the tab bar (horizontal or vertical), omnibox, bookmarks bar, overlays, and `rust://` internal pages, while each web tab owns a child `ICoreWebView2Controller` with `WebResourceRequested` adblocking, `TrySuspend` tab sleeping, and `ICoreWebView2Profile7` extension loading.

**Tech Stack:** Rust (edition 2021), `tao 0.38`, `webview2-com 0.39`, `windows 0.62`, `serde`/`serde_json`, `url 2`, `ureq 3`, `zip 8`, `dirs 6`, `chrono 0.4`, vanilla TypeScript/HTML/CSS (bundled via `include_str!` into the single `.exe` for zero external UI asset overhead).

**Spec:** `C:\Users\USER\.gemini\antigravity\scratch\rust-browser\docs\superpowers\specs\2026-12-22-rust-browser-design.md`

## Global Constraints

- App name: **Rust Browser**; internal URL scheme: `rust://` (`rust://newtab`, `rust://settings`, `rust://history`, `rust://bookmarks`, `rust://downloads`, `rust://extensions`); data dir: `%LOCALAPPDATA%\RustBrowser`.
- Target platform: Windows 10/11 x86_64 MSVC; reuse cached crates (`tao 0.38`, `webview2-com 0.39`, `windows 0.62`, `ureq 3`, `zip 8`, `url 2`, `serde 1`, `dirs 6`, `chrono 0.4`).
- Single shared `ICoreWebView2Environment` with `AreBrowserExtensionsEnabled = true` for all normal tabs; Incognito (`Ctrl+Shift+N`) uses `SetIsInPrivateModeEnabled(true)` and writes zero history/session entries.
- Adblock defaults to ON, toggleable globally in `rust://settings` and per-host via the address-bar shield; default tab sleep timeout = 5 minutes (configurable/off), never suspending active, pinned, or audible tabs.
- All user-visible UI strings in Turkish (matching user preference), dark theme default with light theme switch.

## Review Focus

1. **Zip-slip / malformed CRX3 archive:** A crafted `.crx` containing `../` paths or truncated CRX3 header must return `Err` and never write outside the target extension directory — pinned in Task 3 tests.
2. **Adblock breaking first-party sites or whitelisted domains:** A whitelisted host (e.g. `example.com`) or first-party main-document navigation must never be blocked, and toggling global adblock OFF must immediately pass all requests — pinned in Task 2 tests.
3. **Omnibox input ambiguity:** Inputs like `localhost:8080`, `192.168.1.1`, `youtube.com`, `rust://settings`, and multi-word queries like `rust browser nedir` must classify cleanly into direct URL vs search URL — pinned in Task 1 tests.
4. **Tab sleep safety (`TrySuspend`):** Active, pinned, audible, or `rust://` internal tabs must never be selected for suspension, and resuming a suspended tab must immediately clear its sleeping state — pinned in Task 1 tests.
5. **Corrupted or missing persisted JSON state:** Missing or invalid `state.json` on startup must fall back cleanly to valid defaults without crashing — pinned in Task 1 tests.

---

### Task 1: Workspace + `kb-core` (State, Persistence, Omnibox, Tab Sleep Policy)

**Files:**
- Create: `Cargo.toml`
- Create: `crates/kb-core/Cargo.toml`
- Create: `crates/kb-core/src/lib.rs`
- Create: `crates/kb-core/src/settings.rs`
- Create: `crates/kb-core/src/store.rs`
- Create: `crates/kb-core/src/omnibox.rs`
- Create: `crates/kb-core/src/tabs.rs`
- Test: `crates/kb-core/tests/core_tests.rs`

**Interfaces:**
- Produces:
  - `BrowserSettings` (`adblock_enabled: bool`, `adblock_whitelist: Vec<String>`, `adblock_custom_domains: Vec<String>`, `sleep_timeout_secs: u64`, `search_engine: SearchEngine`, `theme: ThemeMode`, `tab_layout: TabLayout`, `show_bookmarks_bar: bool`, `restore_session: bool`)
  - `BrowserStore::load_or_default(dir: &Path) -> Self`, `save(&self) -> Result<(), String>`, `record_visit(url, title)`, `search_history(query, limit)`, `clear_history()`, `toggle_bookmark(url, title) -> bool`, `is_bookmarked(url) -> bool`, `add_download(...)`, `update_download(...)`
  - `resolve_omnibox_input(raw: &str, engine: SearchEngine) -> String`
  - `TabMeta` + `select_tabs_to_sleep(tabs: &[TabMeta], active_id: u64, now_secs: u64, timeout_secs: u64) -> Vec<u64>`

- [ ] **Step 1: Scaffold workspace `Cargo.toml` and `crates/kb-core/Cargo.toml`, then write failing unit tests in `crates/kb-core/tests/core_tests.rs`**

Tests to include:
- `omnibox_resolves_urls_localhost_internal_and_queries`: asserts `rust://settings` -> `rust://settings`, `localhost:3000` -> `http://localhost:3000`, `192.168.1.1` -> `http://192.168.1.1`, `youtube.com` -> `https://youtube.com`, `rust browser nedir` -> Google search URL with encoded query, and DuckDuckGo/Bing/Yandex URLs.
- `store_persists_bookmarks_history_and_recovers_from_corrupt_json`: asserts roundtrip save/load in `tempdir`, bookmark toggle add/remove, history deduplication/ordering, and graceful fallback on invalid JSON.
- `tab_sleep_policy_skips_active_pinned_audible_and_internal_tabs`: asserts only inactive, unpinned, non-audible, http(s) tabs older than `timeout_secs` are returned; `timeout_secs == 0` returns empty.

- [ ] **Step 2: Run `cargo test -p kb-core` and confirm it fails before implementation**

- [ ] **Step 3: Implement `settings.rs`, `store.rs`, `omnibox.rs`, `tabs.rs`, and `lib.rs` in `crates/kb-core`**

- [ ] **Step 4: Run `cargo test -p kb-core` and verify all tests pass**

- [ ] **Step 5: Initialize git repo and commit `feat(core): add settings, store, omnibox, and tab sleep policy`**

---

### Task 2: `kb-adblock` (Rust Network Ad/Tracker Blocker + Cosmetic/YouTube Filter)

**Files:**
- Create: `crates/kb-adblock/Cargo.toml`
- Create: `crates/kb-adblock/src/lib.rs`
- Create: `crates/kb-adblock/src/rules.rs`
- Test: `crates/kb-adblock/tests/adblock_tests.rs`

**Interfaces:**
- Consumes: `url::Url`
- Produces:
  - `AdblockEngine::new(enabled: bool, whitelist: &[String], custom_domains: &[String]) -> Self`
  - `AdblockEngine::should_block(&self, request_url: &str, page_url: &str, is_main_frame: bool) -> bool`
  - `AdblockEngine::set_enabled(&mut self, enabled: bool)`
  - `AdblockEngine::set_site_whitelisted(&mut self, host: &str, whitelisted: bool)`
  - `AdblockEngine::is_site_whitelisted(&self, host: &str) -> bool`
  - `AdblockEngine::cosmetic_script_for_host(&self, host: &str) -> Option<String>` (returns lightweight CSS/YouTube ad-skipper JS when enabled and host not whitelisted)

- [ ] **Step 1: Create `crates/kb-adblock/Cargo.toml` and write failing tests in `crates/kb-adblock/tests/adblock_tests.rs`**

Tests to include:
- `blocks_known_ad_and_tracker_subresources`: asserts `https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js`, `https://www.google-analytics.com/g/collect`, `https://doubleclick.net/pixel`, `https://youtube.com/api/stats/ads?...` are blocked when `is_main_frame == false`.
- `never_blocks_main_frame_or_whitelisted_page_or_when_disabled`: asserts `is_main_frame == true` returns `false`, whitelisted `page_url` returns `false`, `set_enabled(false)` returns `false`, and normal first-party assets (`https://github.githubassets.com/app.js`) return `false`.
- `custom_domain_and_cosmetic_script_respect_toggle`: asserts adding custom blocked domain works immediately and `cosmetic_script_for_host` returns `None` when disabled or whitelisted.

- [ ] **Step 2: Run `cargo test -p kb-adblock` and confirm failure**

- [ ] **Step 3: Implement domain-suffix `HashSet` + URL path/query pattern rules + built-in Turkish/global ad & tracker domain list + YouTube cosmetic/skip script in `crates/kb-adblock`**

- [ ] **Step 4: Run `cargo test -p kb-adblock` and verify all tests pass**

- [ ] **Step 5: Commit `feat(adblock): add network-level Rust ad and tracker blocker`**

---

### Task 3: `kb-crx` (Chrome Web Store ID Extractor, CRX3 Unpacker, Extension Scanner)

**Files:**
- Create: `crates/kb-crx/Cargo.toml`
- Create: `crates/kb-crx/src/lib.rs`
- Test: `crates/kb-crx/tests/crx_tests.rs`

**Interfaces:**
- Produces:
  - `InstalledExtension` (`id: String`, `name: String`, `version: String`, `description: String`, `path: PathBuf`, `enabled: bool`)
  - `extract_cws_extension_id(raw_url: &str) -> Option<String>` (supports both `chromewebstore.google.com/detail/.../<32-char-id>` and legacy `chrome.google.com/webstore/detail/.../<32-char-id>`)
  - `crx_download_url(ext_id: &str) -> String`
  - `extract_crx_bytes(crx_bytes: &[u8], dest_dir: &Path) -> Result<InstalledExtension, String>` (validates `Cr24` magic, supports CRX3 & CRX2 header offsets, prevents zip-slip `../` traversal, parses `manifest.json`)
  - `download_and_unpack_cws(ext_id: &str, extensions_root: &Path) -> Result<InstalledExtension, String>`
  - `read_extension_manifest(dir: &Path, id_fallback: &str) -> Result<InstalledExtension, String>`

- [ ] **Step 1: Create `crates/kb-crx/Cargo.toml` and write failing tests in `crates/kb-crx/tests/crx_tests.rs`**

Tests to include:
- `extracts_cws_extension_ids_from_new_and_legacy_urls`: tests valid 32-char `[a-p]` IDs and rejects non-store URLs.
- `unpacks_valid_crx3_archive_and_reads_manifest`: builds a synthetic CRX3 byte buffer (`Cr24` + version 3 + header len + dummy header + real ZIP containing `manifest.json`) and asserts clean extraction and metadata parsing.
- `rejects_zip_slip_and_truncated_crx_headers`: builds a synthetic CRX3 containing `../evil.txt` and asserts `Err` with zero files written outside `dest_dir`; tests invalid magic and truncated bytes.

- [ ] **Step 2: Run `cargo test -p kb-crx` and confirm failure**

- [ ] **Step 3: Implement `crates/kb-crx/src/lib.rs`**

- [ ] **Step 4: Run `cargo test -p kb-crx` and verify all tests pass**

- [ ] **Step 5: Commit `feat(crx): add Chrome Web Store CRX3 downloader and safe unpacker`**

---

### Task 4: `kb-app` Win32/WebView2 Browser Host & `ui/` Chrome-Style Fluid Shell

**Files:**
- Create: `crates/kb-app/Cargo.toml`
- Create: `crates/kb-app/src/main.rs` (Win32 frameless `tao` event loop, DWM dark/rounded chrome, hotkeys, single-instance / new incognito window launcher)
- Create: `crates/kb-app/src/browser.rs` (Shared `ICoreWebView2Environment`, tab lifecycle, `TrySuspend` sleeper, `WebResourceRequested` adblock hook, `DownloadStarting` tracker, `AddBrowserExtension` / enable / remove, Win32 process RAM sampler, IPC command dispatcher)
- Create: `crates/kb-app/src/chrome_html.rs` (embeds `ui/index.html`, `ui/styles.css`, `ui/app.js` cleanly)
- Create: `ui/index.html`
- Create: `ui/styles.css` (Chrome-inspired crisp dark/light design, horizontal & vertical tab layouts, smooth GPU transitions, no AI slop)
- Create: `ui/app.js` (tabs, omnibox + autocomplete, adblock shield popup, bookmarks bar, find-in-page bar, CWS install bar, internal pages `rust://newtab`, `rust://settings`, `rust://history`, `rust://bookmarks`, `rust://downloads`, `rust://extensions`)

**Interfaces:**
- Consumes: `kb_core`, `kb_adblock`, `kb_crx`
- Produces: `target/release/rust-browser.exe`

**Key Implementation Details:**
- **Single Shared Environment:** `CreateCoreWebView2EnvironmentWithOptions` with `--disable-features=msWebOOUI` and `ICoreWebView2EnvironmentOptions6::SetAreBrowserExtensionsEnabled(true)`.
- **Chrome UI vs Content WebView Layout & Zero Z-Order Clipping:**
  - The Chrome Shell WebView covers the full window (`0, 0, w, h`) and renders the frameless top bar (tabs + omnibox + optional bookmarks bar + optional CWS banner + optional find bar) and all `rust://` internal pages.
  - When an `http(s)://` tab is active AND no modal/dropdown overlay is open, the active tab's WebView2 controller sits cleanly inside the content rect (`x, y, cw, ch`, accounting for horizontal vs vertical tab sidebar).
  - When the user opens a full panel or internal page (`rust://settings`, `rust://history`, `rust://bookmarks`, `rust://downloads`, `rust://extensions`, `rust://newtab`), or opens an overlay dropdown (Omnibox suggestions, Adblock shield popup, Main menu `⋮`), we smoothly toggle a side-docked panel (shrinking content width with zero flicker) or temporarily display the overlay cleanly above/in-place so nothing is ever clipped behind a WebView2 HWND.
- **Native Shortcuts:** `Ctrl+T`, `Ctrl+W`, `Ctrl+Shift+T`, `Ctrl+L`, `Ctrl+R`/`F5`, `Ctrl+D`, `Ctrl+H`, `Ctrl+J`, `Ctrl+F`, `Ctrl+Shift+B`, `Ctrl+Shift+N` (launches new `--incognito` window), `Ctrl+Tab`/`Ctrl+Shift+Tab`, `Ctrl+1..9`, `Ctrl++`/`-`/`0`, `F12`, `Alt+Left`/`Alt+Right`.
- **Tab Sleeping Loop:** Periodic timer checks `kb_core::tabs::select_tabs_to_sleep` and calls `ICoreWebView2_3::TrySuspend` on hidden idle tabs; activating a sleeping tab automatically resumes it (`SetIsVisible(true)` + `Resume()`).
- **Live RAM Metric:** `K32GetProcessMemoryInfo` / WebView2 browser PID working set reported to the UI status pill and `rust://settings`.

- [ ] **Step 1: Create `crates/kb-app/Cargo.toml`, `ui/index.html`, `ui/styles.css`, `ui/app.js`**
- [ ] **Step 2: Implement `crates/kb-app/src/chrome_html.rs`, `crates/kb-app/src/browser.rs`, and `crates/kb-app/src/main.rs`**
- [ ] **Step 3: Run `cargo check --workspace` and fix any Win32/COM type issues until zero warnings**
- [ ] **Step 4: Run `cargo test --workspace` and verify all workspace tests pass**
- [ ] **Step 5: Commit `feat(app): implement Rust Browser host, WebView2 manager, and UI shell`**

---

### Task 5: Release Build, Live Verification & Desktop Shortcut

**Files:**
- Create: Desktop shortcut `C:\Users\USER\OneDrive\Masaüstü\Rust Browser.lnk` -> `C:\Users\USER\AppData\Local\RustBrowser\rust-browser.exe`

- [ ] **Step 1: Build optimized release binary: `cargo build --release -p kb-app`**
- [ ] **Step 2: Install to `%LOCALAPPDATA%\RustBrowser\rust-browser.exe` and create Desktop shortcut**
- [ ] **Step 3: Launch `rust-browser.exe`, verify clean startup, zero crash/error logs, check process RAM usage, and verify `--incognito` flag**
- [ ] **Step 4: Run final `cargo test --workspace` and `git status` verification**
