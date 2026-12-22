use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Once, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chrono::Utc;
use kb_adblock::{normalize_host, AdblockEngine};
use kb_core::{
    default_chrome_profile_dir, import_chrome_profile_into_store, is_internal_url,
    resolve_omnibox_input, select_tabs_to_sleep, Bookmark, BookmarksBarMode, BrowserSettings,
    BrowserStore, DownloadItem, HistoryEntry, SessionTab, TabMeta, ThemeMode,
};
use kb_crx::{
    download_and_unpack_cws, extract_cws_extension_id, read_extension_manifest,
    scan_installed_extensions, InstalledExtension,
};
use serde::{Deserialize, Serialize};
use tao::event_loop::EventLoopProxy;
use tao::window::{ResizeDirection, Window};
use url::Url;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2BrowserExtension,
    ICoreWebView2BrowserExtensionList, ICoreWebView2Controller, ICoreWebView2Controller2,
    ICoreWebView2DownloadOperation, ICoreWebView2Environment, ICoreWebView2Environment10,
    ICoreWebView2Environment8, ICoreWebView2EnvironmentOptions, ICoreWebView2Profile7,
    ICoreWebView2_13, ICoreWebView2_15, ICoreWebView2_3, ICoreWebView2_4, ICoreWebView2_8,
    COREWEBVIEW2_COLOR, COREWEBVIEW2_DOWNLOAD_STATE, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
};
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, BrowserExtensionEnableCompletedHandler,
    BrowserExtensionRemoveCompletedHandler, BytesReceivedChangedEventHandler,
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DOMContentLoadedEventHandler,
    DocumentTitleChangedEventHandler, DownloadStartingEventHandler, FaviconChangedEventHandler,
    HistoryChangedEventHandler, IsDocumentPlayingAudioChangedEventHandler,
    IsMutedChangedEventHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler, SourceChangedEventHandler,
    StateChangedEventHandler, TrySuspendCompletedHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler,
};
use windows::Win32::Foundation::{CloseHandle, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_F12, VK_F5, VK_LEFT, VK_MENU, VK_OEM_MINUS, VK_OEM_PLUS,
    VK_RIGHT, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, ShellExecuteW, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS,
    SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, LoadImageW, RegisterClassW,
    SendMessageW, SetWindowPos, ShowWindow, HWND_BOTTOM, HWND_TOP, ICON_BIG, ICON_SMALL,
    IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNA, SW_SHOWNORMAL, WINDOW_EX_STYLE,
    WM_SETICON, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_VISIBLE,
};
use windows_core::{w, Interface, BOOL, HSTRING, PCWSTR, PWSTR};

use crate::chrome_html::build_chrome_html;

const MAX_CLOSED_TABS: usize = 25;
const MIN_ZOOM: f64 = 0.25;
const MAX_ZOOM: f64 = 3.0;
const FRAMELESS_RESIZE_EDGE_DIP: f64 = 4.0;
const DELTA_THROTTLE_MS: u64 = 200;
static DOWNLOAD_SEQ: AtomicU64 = AtomicU64::new(1);
static HOST_CLASS_INIT: Once = Once::new();

#[derive(Debug, Clone)]
pub enum UserEvent {
    ChromeMessage(String),
    DrainPendingCom,
    Shortcut(ShortcutAction),
    CwsInstallFinished {
        ext_id: String,
        result: Result<InstalledExtension, String>,
    },
    Tick,
}

#[derive(Debug, Clone, Copy)]
pub enum ShortcutAction {
    NewTab,
    CloseActiveTab,
    ReopenClosedTab,
    FocusOmnibox,
    Reload,
    BookmarkPage,
    OpenHistory,
    OpenDownloads,
    OpenFind,
    ToggleBookmarksBar,
    OpenIncognito,
    NextTab,
    PrevTab,
    SwitchTabIndex(usize),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    OpenDevTools,
    GoBack,
    GoForward,
}

/// STA-confined COM events queued by WebView2 callbacks on the UI thread.
enum PendingComEvent {
    TabControllerCreated {
        tab_id: u64,
        gen: u64,
        result: Result<ICoreWebView2Controller, String>,
    },
    NavigationStarting {
        tab_id: u64,
        gen: u64,
        url: String,
    },
    NavigationCompleted {
        tab_id: u64,
        gen: u64,
    },
    DomContentLoaded {
        tab_id: u64,
        gen: u64,
    },
    SourceChanged {
        tab_id: u64,
        gen: u64,
        url: String,
    },
    HistoryChanged {
        tab_id: u64,
        gen: u64,
        can_back: bool,
        can_forward: bool,
    },
    TitleChanged {
        tab_id: u64,
        gen: u64,
        title: String,
    },
    FaviconChanged {
        tab_id: u64,
        gen: u64,
        favicon: String,
    },
    AudioChanged {
        tab_id: u64,
        gen: u64,
        audible: bool,
    },
    MutedChanged {
        tab_id: u64,
        gen: u64,
        muted: bool,
    },
    NewWindowRequested {
        url: String,
    },
    AdBlocked {
        tab_id: u64,
        gen: u64,
    },
    TabSuspended {
        tab_id: u64,
        gen: u64,
        success: bool,
    },
    DownloadStarted {
        item: DownloadItem,
        operation: ICoreWebView2DownloadOperation,
    },
    DownloadUpdated {
        id: String,
        received_bytes: u64,
        total_bytes: u64,
        state: String,
    },
    ExtensionsListLoaded {
        extensions: Vec<ICoreWebView2BrowserExtension>,
    },
    ExtensionAdded {
        path: PathBuf,
        result: Result<ICoreWebView2BrowserExtension, String>,
    },
    ExtensionActionDone {
        toast: Option<(String, String)>,
        refresh: bool,
        removed_ext_id: Option<String>,
    },
}

#[derive(Debug, Clone, Copy)]
struct LogicalRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Default for LogicalRect {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 112.0,
            width: 1280.0,
            height: 700.0,
        }
    }
}

struct Tab {
    id: u64,
    url: String,
    title: String,
    favicon: String,
    pinned: bool,
    muted: bool,
    audible: bool,
    sleeping: bool,
    suspending: bool,
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    blocked_count: u64,
    zoom_factor: f64,
    last_active_secs: u64,
    controller: Option<ICoreWebView2Controller>,
    webview: Option<ICoreWebView2>,
    webview_gen: u64,
    creating: bool,
    pending_navigate: Option<String>,
    lazy_unloaded: bool,
    shared_url: Arc<RwLock<String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TabUiSnapshot {
    id: u64,
    url: String,
    title: String,
    favicon: String,
    pinned: bool,
    muted: bool,
    audible: bool,
    sleeping: bool,
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    blocked_count: u64,
    zoom_factor: f64,
    is_internal: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExtensionUiItem {
    id: String,
    name: String,
    version: String,
    description: String,
    path: String,
    enabled: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatePayload<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    incognito: bool,
    maximized: bool,
    active_tab_id: u64,
    split_tab_id: Option<u64>,
    split_ratio: f64,
    tabs: Vec<TabUiSnapshot>,
    settings: &'a BrowserSettings,
    bookmarks: &'a [Bookmark],
    bookmark_folders: Vec<String>,
    history: Vec<HistoryEntry>,
    downloads: &'a [DownloadItem],
    extensions: Vec<ExtensionUiItem>,
    total_blocked: u64,
    ram_mb: u64,
    sleeping_count: usize,
    cws_ext_id: Option<String>,
    cws_installing: Option<String>,
    active_site_host: Option<String>,
    active_site_whitelisted: bool,
    active_bookmarked: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ChromeCommand {
    UiReady,
    WindowDrag,
    WindowMinimize,
    WindowMaximizeToggle,
    WindowClose,
    WindowResize {
        direction: String,
    },
    OpenIncognitoWindow,
    OpenUrlInIncognito {
        url: String,
    },
    LayoutRect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        #[serde(rename = "overlayOpen")]
        overlay_open: bool,
    },
    NewTab {
        url: Option<String>,
        activate: Option<bool>,
    },
    SwitchTab {
        id: u64,
    },
    CloseTab {
        id: u64,
    },
    ReopenClosedTab,
    PinTab {
        id: u64,
    },
    MuteTab {
        id: u64,
    },
    DuplicateTab {
        id: u64,
    },
    ToggleSplitView {
        #[serde(rename = "secondaryTabId")]
        secondary_tab_id: Option<u64>,
    },
    SwapSplitTabs,
    SetSplitRatio {
        ratio: f64,
    },
    SleepBackgroundTabs,
    Navigate {
        input: String,
    },
    GoBack,
    GoForward,
    ReloadOrStop,
    GoHome,
    ZoomDelta {
        delta: f64,
    },
    ZoomReset,
    OpenDevTools,
    FindInPage {
        query: String,
        backwards: bool,
    },
    ClearFind,
    SetAdblockEnabled {
        enabled: bool,
    },
    ToggleSiteWhitelist {
        host: String,
    },
    AddWhitelistHost {
        host: String,
    },
    RemoveWhitelistHost {
        host: String,
    },
    AddCustomDomain {
        domain: String,
    },
    RemoveCustomDomain {
        domain: String,
    },
    UpdateSettings {
        settings: BrowserSettings,
    },
    ToggleBookmark {
        url: Option<String>,
        title: Option<String>,
    },
    AddBookmark {
        url: String,
        title: String,
        #[serde(default)]
        folder: String,
    },
    UpdateBookmark {
        id: String,
        title: String,
        url: String,
        #[serde(default)]
        folder: String,
    },
    DeleteBookmark {
        id: String,
    },
    MoveBookmark {
        id: String,
        delta: i32,
    },
    RenameBookmarkFolder {
        #[serde(rename = "oldName")]
        old_name: String,
        #[serde(rename = "newName")]
        new_name: String,
    },
    ClearBookmarks,
    ImportChromeData,
    ExportBookmarksHtml,
    ClearHistory,
    OpenDownload {
        path: String,
    },
    ShowDownloadInFolder {
        path: String,
    },
    ClearDownloads,
    InstallCwsExtension {
        #[serde(rename = "extId")]
        ext_id: String,
    },
    PickUnpackedExtension,
    LoadUnpackedExtensionPath {
        path: String,
    },
    ToggleExtension {
        id: String,
        enabled: bool,
    },
    RemoveExtension {
        id: String,
    },
    RefreshExtensions,
}

pub struct BrowserHost {
    hwnd: HWND,
    shell_host_hwnd: HWND,
    content_host_hwnd: HWND,
    proxy: EventLoopProxy<UserEvent>,
    incognito: bool,
    data_dir: PathBuf,
    extensions_dir: PathBuf,
    env: ICoreWebView2Environment,
    shell_controller: ICoreWebView2Controller,
    shell_webview: ICoreWebView2,
    shell_nav_armed: Rc<Cell<bool>>,
    profile7: Option<ICoreWebView2Profile7>,
    store: BrowserStore,
    adblock: Arc<RwLock<AdblockEngine>>,
    tabs: Vec<Tab>,
    closed_tabs: Vec<SessionTab>,
    active_tab_id: u64,
    split_tab_id: Option<u64>,
    split_ratio: f64,
    next_tab_id: u64,
    total_blocked: u64,
    ram_mb: u64,
    tick_counter: u64,
    content_rect: LogicalRect,
    overlay_open: bool,
    ui_ready: bool,
    maximized: bool,
    scale_factor: f64,
    phys_size: (u32, u32),
    pending_com: Rc<RefCell<Vec<PendingComEvent>>>,
    active_downloads: HashMap<String, ICoreWebView2DownloadOperation>,
    loaded_extensions: Vec<ExtensionUiItem>,
    ext_handles: HashMap<String, ICoreWebView2BrowserExtension>,
    ext_path_map: HashMap<String, PathBuf>,
    disk_ext_by_path: HashMap<String, InstalledExtension>,
    disk_ext_by_name: HashMap<String, InstalledExtension>,
    cws_installing: Option<String>,
    auto_loaded_disk_exts: bool,
    state_dirty: bool,
    last_adblock_emit: Option<Instant>,
    last_download_emit: Option<Instant>,
}

impl Drop for BrowserHost {
    fn drop(&mut self) {
        unsafe {
            if !self.content_host_hwnd.is_invalid() {
                let _ = DestroyWindow(self.content_host_hwnd);
            }
            if !self.shell_host_hwnd.is_invalid() {
                let _ = DestroyWindow(self.shell_host_hwnd);
            }
        }
    }
}

impl BrowserHost {
    pub fn new(
        window: &Window,
        hwnd: HWND,
        proxy: EventLoopProxy<UserEvent>,
        incognito: bool,
        initial_urls: Vec<String>,
    ) -> Result<Self, String> {
        let data_dir = BrowserStore::default_data_dir();
        let extensions_dir = data_dir.join("Extensions");
        let wv2_data_dir = data_dir.join("WebView2Data");

        let _ = std::fs::create_dir_all(&data_dir);
        let _ = std::fs::create_dir_all(&extensions_dir);
        let _ = std::fs::create_dir_all(&wv2_data_dir);

        let mut store = BrowserStore::load_or_default(&data_dir);
        if !store.settings.show_bookmarks_bar
            && store.settings.bookmarks_bar_mode == BookmarksBarMode::Always
        {
            store.settings.bookmarks_bar_mode = BookmarksBarMode::Hidden;
        } else {
            store.settings.show_bookmarks_bar =
                store.settings.bookmarks_bar_mode != BookmarksBarMode::Hidden;
        }
        if incognito {
            store.history.clear();
            store.downloads.clear();
            store.session_tabs.clear();
        } else if store.bookmarks.is_empty() && store.history.is_empty() {
            if let Some(chrome_dir) = default_chrome_profile_dir() {
                if let Ok(summary) = import_chrome_profile_into_store(&chrome_dir, &mut store) {
                    if summary.bookmarks_added + summary.history_added + summary.downloads_added > 0
                    {
                        let _ = store.save();
                    }
                }
            }
        }
        apply_window_theme(hwnd, store.settings.theme);

        let adblock = Arc::new(RwLock::new(AdblockEngine::new(
            store.settings.adblock_enabled,
            &store.settings.adblock_whitelist,
            &store.settings.adblock_custom_domains,
        )));

        let inner_size = window.inner_size();
        let scale_factor = window.scale_factor();

        // Dedicated Win32 child host containers enforce deterministic Z-order:
        // `shell_host_hwnd` at HWND_BOTTOM (Chrome UI) and `content_host_hwnd` at HWND_TOP (active web tab).
        let (shell_host_hwnd, content_host_hwnd) =
            create_host_containers(hwnd, inner_size.width as i32, inner_size.height as i32)?;

        let env = create_shared_environment(&wv2_data_dir)?;
        let shell_nav_armed = Rc::new(Cell::new(false));
        let (shell_controller, shell_webview) = create_shell_webview(
            &env,
            shell_host_hwnd,
            &proxy,
            shell_nav_armed.clone(),
            store.settings.theme,
        )?;

        let profile7 = shell_webview
            .cast::<ICoreWebView2_13>()
            .ok()
            .and_then(|wv13| unsafe { wv13.Profile().ok() })
            .and_then(|profile| profile.cast::<ICoreWebView2Profile7>().ok());

        let ext_path_map = load_extension_path_map(&data_dir);

        let mut host = Self {
            hwnd,
            shell_host_hwnd,
            content_host_hwnd,
            proxy,
            incognito,
            data_dir,
            extensions_dir,
            env,
            shell_controller,
            shell_webview,
            shell_nav_armed,
            profile7,
            store,
            adblock,
            tabs: Vec::new(),
            closed_tabs: Vec::new(),
            active_tab_id: 0,
            split_tab_id: None,
            split_ratio: 0.5,
            next_tab_id: 1,
            total_blocked: 0,
            ram_mb: 0,
            tick_counter: 0,
            content_rect: LogicalRect::default(),
            overlay_open: false,
            ui_ready: false,
            maximized: window.is_maximized(),
            scale_factor,
            phys_size: (inner_size.width, inner_size.height),
            pending_com: Rc::new(RefCell::new(Vec::new())),
            active_downloads: HashMap::new(),
            loaded_extensions: Vec::new(),
            ext_handles: HashMap::new(),
            ext_path_map,
            disk_ext_by_path: HashMap::new(),
            disk_ext_by_name: HashMap::new(),
            cws_installing: None,
            auto_loaded_disk_exts: false,
            state_dirty: false,
            last_adblock_emit: None,
            last_download_emit: None,
        };

        host.resize(inner_size.width, inner_size.height, scale_factor, window.is_maximized());
        host.load_shell_html();
        host.init_initial_tabs(initial_urls);
        host.ram_mb = host.sample_ram_mb();
        host.refresh_extensions();

        Ok(host)
    }

    fn load_shell_html(&self) {
        let html = build_chrome_html();
        let h = HSTRING::from(html);
        self.shell_nav_armed.set(true);
        unsafe {
            let _ = self.shell_webview.NavigateToString(&h);
        }
    }

    fn init_initial_tabs(&mut self, initial_urls: Vec<String>) {
        if !initial_urls.is_empty() {
            for (idx, raw) in initial_urls.into_iter().enumerate() {
                let resolved = resolve_omnibox_input(&raw, self.store.settings.search_engine);
                let id = self.create_tab_entry(&resolved, false, false);
                if idx == 0 {
                    self.active_tab_id = id;
                }
            }
            let active = self.active_tab_id;
            self.activate_tab(active);
            return;
        }

        if !self.incognito
            && self.store.settings.restore_session
            && !self.store.session_tabs.is_empty()
        {
            let saved = self.store.session_tabs.clone();
            for (idx, st) in saved.into_iter().enumerate() {
                let is_first = idx == 0;
                let url = if st.url.trim().is_empty() {
                    "rust://newtab".to_string()
                } else {
                    st.url
                };
                // Background restored tabs start lazy-unloaded (0 renderer RAM until clicked).
                let lazy = !is_first && !is_internal_url(&url);
                let id = self.create_tab_entry(&url, st.pinned, lazy);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                    if !st.title.trim().is_empty() {
                        tab.title = st.title;
                    }
                    if lazy {
                        tab.sleeping = true;
                    }
                }
                if is_first {
                    self.active_tab_id = id;
                }
            }
            let active = self.active_tab_id;
            self.activate_tab(active);
            return;
        }

        let id = self.create_tab_entry("rust://newtab", false, false);
        self.active_tab_id = id;
        self.activate_tab(id);
    }

    fn create_tab_entry(&mut self, url: &str, pinned: bool, lazy_unloaded: bool) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let title = default_title_for_url(url);
        self.tabs.push(Tab {
            id,
            url: url.to_string(),
            title,
            favicon: String::new(),
            pinned,
            muted: false,
            audible: false,
            sleeping: lazy_unloaded,
            suspending: false,
            loading: false,
            can_go_back: false,
            can_go_forward: false,
            blocked_count: 0,
            zoom_factor: 1.0,
            last_active_secs: now_secs(),
            controller: None,
            webview: None,
            webview_gen: 0,
            creating: false,
            pending_navigate: None,
            lazy_unloaded,
            shared_url: Arc::new(RwLock::new(url.to_string())),
        });
        id
    }

    pub fn resize(&mut self, width: u32, height: u32, scale_factor: f64, maximized: bool) {
        self.phys_size = (width, height);
        self.scale_factor = if scale_factor > 0.0 { scale_factor } else { 1.0 };
        let max_changed = self.maximized != maximized;
        self.maximized = maximized;

        let full_rect = RECT {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32,
        };
        unsafe {
            let _ = SetWindowPos(
                self.shell_host_hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                width as i32,
                height as i32,
                SWP_NOACTIVATE,
            );
            let _ = self.shell_controller.SetBounds(full_rect);
            let _ = self.shell_controller.SetIsVisible(true);
        }
        self.sync_active_tab_visibility_and_bounds();
        if max_changed {
            self.push_state();
        }
    }

    fn sync_active_tab_visibility_and_bounds(&self) {
        let target_rect = self.compute_physical_content_rect();
        let target_w = target_rect.right - target_rect.left;
        let target_h = target_rect.bottom - target_rect.top;

        let split_id = self.split_tab_id.filter(|&sid| {
            sid != self.active_tab_id && self.tabs.iter().any(|t| t.id == sid)
        });

        let has_active_web = !self.overlay_open
            && target_w > 0
            && target_h > 0
            && self.tabs.iter().any(|t| {
                (t.id == self.active_tab_id || Some(t.id) == split_id)
                    && t.controller.is_some()
                    && !is_internal_url(&t.url)
            });

        if has_active_web {
            let local_rect = RECT {
                left: 0,
                top: 0,
                right: target_w,
                bottom: target_h,
            };
            let split_x = ((target_w as f64) * self.split_ratio.clamp(0.25, 0.75)).round() as i32;
            let left_rect = RECT {
                left: 0,
                top: 0,
                right: (split_x - 2).max(1),
                bottom: target_h,
            };
            let right_rect = RECT {
                left: (split_x + 2).min((target_w - 1).max(0)),
                top: 0,
                right: target_w,
                bottom: target_h,
            };
            unsafe {
                let _ = SetWindowPos(
                    self.content_host_hwnd,
                    Some(HWND_TOP),
                    target_rect.left,
                    target_rect.top,
                    target_w,
                    target_h,
                    SWP_NOACTIVATE,
                );
                let _ = ShowWindow(self.content_host_hwnd, SW_SHOWNA);
                let _ = SetWindowPos(
                    self.shell_host_hwnd,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            for tab in &self.tabs {
                let Some(ctrl) = tab.controller.as_ref() else {
                    continue;
                };
                unsafe {
                    if let Some(sid) = split_id {
                        if tab.id == self.active_tab_id && !is_internal_url(&tab.url) {
                            let _ = ctrl.SetBounds(left_rect);
                            let _ = ctrl.SetIsVisible(true);
                        } else if tab.id == sid && !is_internal_url(&tab.url) {
                            let _ = ctrl.SetBounds(right_rect);
                            let _ = ctrl.SetIsVisible(true);
                        } else {
                            let _ = ctrl.SetIsVisible(false);
                        }
                    } else if tab.id == self.active_tab_id && !is_internal_url(&tab.url) {
                        let _ = ctrl.SetBounds(local_rect);
                        let _ = ctrl.SetIsVisible(true);
                    } else {
                        let _ = ctrl.SetIsVisible(false);
                    }
                }
            }
        } else {
            for tab in &self.tabs {
                if let Some(ctrl) = tab.controller.as_ref() {
                    unsafe {
                        let _ = ctrl.SetIsVisible(false);
                    }
                }
            }
            unsafe {
                let _ = ShowWindow(self.content_host_hwnd, SW_HIDE);
            }
        }
    }

    fn compute_physical_content_rect(&self) -> RECT {
        compute_physical_content_rect_for(
            self.content_rect,
            self.phys_size,
            self.scale_factor,
            self.maximized,
        )
    }

    fn save_store(&self) {
        if !self.incognito {
            let _ = self.store.save();
        }
    }

    pub fn save_session_on_exit(&mut self) {
        if self.incognito {
            return;
        }
        self.store.session_tabs = self
            .tabs
            .iter()
            .map(|t| SessionTab {
                url: t.url.clone(),
                title: t.title.clone(),
                pinned: t.pinned,
            })
            .collect();
        let _ = self.store.save();
    }

    pub fn handle_tick(&mut self) {
        self.tick_counter = self.tick_counter.saturating_add(1);
        let new_ram = self.sample_ram_mb();
        let ram_changed = new_ram != self.ram_mb;
        self.ram_mb = new_ram;

        // Every 15 seconds (3 ticks of 5s), evaluate tab sleeping policy.
        if self.tick_counter.is_multiple_of(3) {
            self.run_tab_sleep_check();
        }

        if ram_changed || self.state_dirty {
            self.push_state();
        }
    }

    fn run_tab_sleep_check(&mut self) {
        let timeout = self.store.settings.sleep_timeout_secs;
        if timeout == 0 {
            return;
        }
        let metas: Vec<TabMeta> = self
            .tabs
            .iter()
            .filter(|t| t.controller.is_some())
            .map(|t| TabMeta {
                id: t.id,
                url: t.url.clone(),
                title: t.title.clone(),
                pinned: t.pinned,
                audible: t.audible,
                sleeping: t.sleeping,
                last_active_secs: t.last_active_secs,
            })
            .collect();

        let to_sleep = select_tabs_to_sleep(&metas, self.active_tab_id, now_secs(), timeout);
        for id in to_sleep {
            self.suspend_tab(id);
        }
    }

    fn sleep_background_tabs_now(&mut self) {
        let candidates: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| {
                t.id != self.active_tab_id
                    && !t.pinned
                    && !t.audible
                    && !t.sleeping
                    && !t.suspending
                    && t.controller.is_some()
                    && !is_internal_url(&t.url)
            })
            .map(|t| t.id)
            .collect();

        let count = candidates.len();
        for id in candidates {
            self.suspend_tab(id);
        }
        if count > 0 {
            self.send_toast(
                &format!("{count} arka plan sekmesi uyku moduna alınıyor"),
                "success",
            );
        } else {
            self.send_toast("Uyutulacak uygun arka plan sekmesi yok", "info");
        }
    }

    fn suspend_tab(&mut self, tab_id: u64) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        if tab.id == self.active_tab_id
            || tab.pinned
            || tab.audible
            || tab.sleeping
            || tab.suspending
        {
            return;
        }
        let Some(ctrl) = tab.controller.clone() else {
            return;
        };
        let Some(webview) = tab.webview.clone() else {
            return;
        };
        let Ok(wv3) = webview.cast::<ICoreWebView2_3>() else {
            return;
        };

        tab.suspending = true;
        let gen = tab.webview_gen;
        unsafe {
            let _ = ctrl.SetIsVisible(false);
        }
        let queue = Rc::clone(&self.pending_com);
        let proxy = self.proxy.clone();
        let handler = TrySuspendCompletedHandler::create(Box::new(move |hr, is_successful| {
            queue.borrow_mut().push(PendingComEvent::TabSuspended {
                tab_id,
                gen,
                success: hr.is_ok() && is_successful,
            });
            let _ = proxy.send_event(UserEvent::DrainPendingCom);
            Ok(())
        }));
        unsafe {
            let _ = wv3.TrySuspend(&handler);
        }
    }

    fn activate_tab(&mut self, tab_id: u64) {
        if !self.tabs.iter().any(|t| t.id == tab_id) {
            return;
        }
        // Update previous active tab's last_active_secs so sleep timer starts from when user left it.
        let prev_id = self.active_tab_id;
        if self.split_tab_id == Some(tab_id) && prev_id != tab_id && self.tabs.iter().any(|t| t.id == prev_id) {
            // Clicking the secondary split tab swaps panes cleanly so split view stays intact.
            self.split_tab_id = Some(prev_id);
        }
        let now = now_secs();
        if let Some(prev) = self.tabs.iter_mut().find(|t| t.id == prev_id) {
            prev.last_active_secs = now;
        }

        self.active_tab_id = tab_id;

        let mut need_spawn_url: Option<String> = None;
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.last_active_secs = now;

            if tab.lazy_unloaded {
                tab.lazy_unloaded = false;
                tab.sleeping = false;
                tab.suspending = false;
                if !is_internal_url(&tab.url) {
                    need_spawn_url = Some(tab.url.clone());
                }
            } else if tab.sleeping || tab.suspending {
                if let Some(wv) = tab.webview.as_ref() {
                    if let Ok(wv3) = wv.cast::<ICoreWebView2_3>() {
                        unsafe {
                            let _ = wv3.Resume();
                        }
                    }
                }
                tab.sleeping = false;
                tab.suspending = false;
            } else if tab.controller.is_none() && !tab.creating && !is_internal_url(&tab.url) {
                need_spawn_url = Some(tab.url.clone());
            }
        }

        if let Some(url) = need_spawn_url {
            self.ensure_tab_webview_and_navigate(tab_id, url);
        }
        self.sync_active_tab_visibility_and_bounds();
        self.push_state();
    }

    fn navigate_tab(&mut self, tab_id: u64, url: String) {
        let is_internal = is_internal_url(&url);
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.url = url.clone();
            tab.lazy_unloaded = false;
            if let Ok(mut shared) = tab.shared_url.write() {
                *shared = url.clone();
            }
            if is_internal {
                // Fully close any existing WebView2 controller so media/scripts stop immediately.
                tab.webview_gen = tab.webview_gen.wrapping_add(1);
                tab.shared_url = Arc::new(RwLock::new(url.clone()));
                if let Some(ctrl) = tab.controller.take() {
                    unsafe {
                        let _ = ctrl.Close();
                    }
                }
                tab.webview = None;
                tab.creating = false;
                tab.pending_navigate = None;
                tab.title = default_title_for_url(&url);
                tab.favicon.clear();
                tab.loading = false;
                tab.audible = false;
                tab.can_go_back = false;
                tab.can_go_forward = false;
                tab.blocked_count = 0;
                tab.zoom_factor = 1.0;
                tab.sleeping = false;
                tab.suspending = false;
            } else {
                tab.loading = true;
                tab.blocked_count = 0;
                if tab.sleeping || tab.suspending {
                    if let Some(wv) = tab.webview.as_ref() {
                        if let Ok(wv3) = wv.cast::<ICoreWebView2_3>() {
                            unsafe {
                                let _ = wv3.Resume();
                            }
                        }
                    }
                    tab.sleeping = false;
                    tab.suspending = false;
                }
            }
        }

        if !is_internal {
            self.ensure_tab_webview_and_navigate(tab_id, url);
        }
        self.sync_active_tab_visibility_and_bounds();
        self.push_state();
    }

    fn ensure_tab_webview_and_navigate(&mut self, tab_id: u64, url: String) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };

        if let Some(wv) = tab.webview.as_ref() {
            let h = HSTRING::from(&url);
            unsafe {
                let _ = wv.Navigate(&h);
            }
            return;
        }

        tab.pending_navigate = Some(url);
        if tab.creating {
            return;
        }
        tab.creating = true;
        tab.webview_gen = tab.webview_gen.wrapping_add(1);
        let gen = tab.webview_gen;

        let queue = Rc::clone(&self.pending_com);
        let proxy = self.proxy.clone();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |hr, controller| {
                let result = match (hr, controller) {
                    (Ok(()), Some(ctrl)) => Ok(ctrl),
                    (Err(e), _) => Err(format!("WebView2 controller error: {e}")),
                    (Ok(()), None) => Err("WebView2 controller was null".to_string()),
                };
                queue.borrow_mut().push(PendingComEvent::TabControllerCreated {
                    tab_id,
                    gen,
                    result,
                });
                let _ = proxy.send_event(UserEvent::DrainPendingCom);
                Ok(())
            },
        ));

        let create_res: Result<(), String> = if self.incognito {
            match self.env.cast::<ICoreWebView2Environment10>() {
                Ok(env10) => unsafe {
                    env10
                        .CreateCoreWebView2ControllerOptions()
                        .and_then(|opts| {
                            opts.SetIsInPrivateModeEnabled(true)?;
                            env10.CreateCoreWebView2ControllerWithOptions(
                                self.content_host_hwnd,
                                &opts,
                                &handler,
                            )
                        })
                        .map_err(|e| format!("Gizli mod (InPrivate) başlatılamadı: {e}"))
                },
                Err(e) => Err(format!(
                    "WebView2 InPrivate arabirimi desteklenmiyor (normal moda düşülmedi): {e}"
                )),
            }
        } else {
            unsafe {
                self.env
                    .CreateCoreWebView2Controller(self.content_host_hwnd, &handler)
                    .map_err(|e| format!("Sekme başlatılamadı: {e}"))
            }
        };

        if let Err(err) = create_res {
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                tab.creating = false;
                tab.loading = false;
            }
            self.send_toast(&err, "error");
        }
    }

    fn attach_tab_controller(
        &mut self,
        tab_id: u64,
        gen: u64,
        controller: ICoreWebView2Controller,
    ) {
        let Some(tab_idx) = self.tabs.iter().position(|t| t.id == tab_id) else {
            unsafe {
                let _ = controller.Close();
            }
            return;
        };

        // If generation changed or the tab navigated to an internal rust:// URL while creation was in-flight, close immediately.
        if self.tabs[tab_idx].webview_gen != gen || is_internal_url(&self.tabs[tab_idx].url) {
            if self.tabs[tab_idx].webview_gen == gen {
                self.tabs[tab_idx].creating = false;
                self.tabs[tab_idx].pending_navigate = None;
            }
            unsafe {
                let _ = controller.Close();
            }
            return;
        }

        let Ok(webview) = (unsafe { controller.CoreWebView2() }) else {
            self.tabs[tab_idx].creating = false;
            self.tabs[tab_idx].loading = false;
            return;
        };

        // Theme-matched background before page paints to prevent white flash.
        if let Ok(ctrl2) = controller.cast::<ICoreWebView2Controller2>() {
            let bg = theme_bg_color(self.store.settings.theme, false);
            unsafe {
                let _ = ctrl2.SetDefaultBackgroundColor(bg);
            }
        }

        // Configure tab settings.
        if let Ok(settings) = unsafe { webview.Settings() } {
            unsafe {
                let _ = settings.SetIsStatusBarEnabled(true);
                let _ = settings.SetAreDefaultContextMenusEnabled(true);
                let _ = settings.SetAreDevToolsEnabled(true);
                let _ = settings.SetIsZoomControlEnabled(true);
            }
        }

        // Attach keyboard accelerator hook so Ctrl+T/W/L/F/etc. work even when webpage has focus.
        attach_accelerator_handler(&controller, self.proxy.clone());

        // Attach Adblock WebResourceRequested hook.
        {
            let adblock = Arc::clone(&self.adblock);
            let env_clone = self.env.clone();
            let shared_url = Arc::clone(&self.tabs[tab_idx].shared_url);
            let queue = Rc::clone(&self.pending_com);
            let proxy = self.proxy.clone();

            unsafe {
                let _ = webview.AddWebResourceRequestedFilter(
                    w!("*"),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                );
            }

            let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                unsafe {
                    let _ = args.ResourceContext(&mut ctx);
                }
                let is_main_frame = ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT;
                if is_main_frame {
                    return Ok(());
                }

                let Ok(req) = (unsafe { args.Request() }) else {
                    return Ok(());
                };
                let mut uri_pwstr = PWSTR::null();
                if unsafe { req.Uri(&mut uri_pwstr) }.is_err() {
                    return Ok(());
                }
                let req_uri = take_pwstr(uri_pwstr);
                let page_url = shared_url
                    .read()
                    .map(|g| g.clone())
                    .unwrap_or_default();

                let should_block = adblock
                    .read()
                    .map(|eng| eng.should_block(&req_uri, &page_url, is_main_frame))
                    .unwrap_or(false);

                if should_block {
                    if let Ok(resp) = unsafe {
                        env_clone.CreateWebResourceResponse(
                            None,
                            204,
                            w!("Blocked"),
                            w!("Content-Type: text/plain"),
                        )
                    } {
                        unsafe {
                            let _ = args.SetResponse(&resp);
                        }
                        queue
                            .borrow_mut()
                            .push(PendingComEvent::AdBlocked { tab_id, gen });
                        let _ = proxy.send_event(UserEvent::DrainPendingCom);
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_WebResourceRequested(&handler, &mut token);
            }
        }

        // NavigationStarting
        {
            let queue = Rc::clone(&self.pending_com);
            let proxy = self.proxy.clone();
            let shared_url = Arc::clone(&self.tabs[tab_idx].shared_url);
            let handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri_pwstr = PWSTR::null();
                    if unsafe { args.Uri(&mut uri_pwstr) }.is_ok() {
                        let url = take_pwstr(uri_pwstr);
                        if let Ok(mut g) = shared_url.write() {
                            *g = url.clone();
                        }
                        queue
                            .borrow_mut()
                            .push(PendingComEvent::NavigationStarting { tab_id, gen, url });
                        let _ = proxy.send_event(UserEvent::DrainPendingCom);
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_NavigationStarting(&handler, &mut token);
            }
        }

        // DOMContentLoaded (early cosmetic/YouTube adblock injection)
        if let Ok(wv2) = webview.cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_2>()
        {
            let queue = Rc::clone(&self.pending_com);
            let proxy = self.proxy.clone();
            let handler = DOMContentLoadedEventHandler::create(Box::new(move |_, _| {
                queue
                    .borrow_mut()
                    .push(PendingComEvent::DomContentLoaded { tab_id, gen });
                let _ = proxy.send_event(UserEvent::DrainPendingCom);
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = wv2.add_DOMContentLoaded(&handler, &mut token);
            }
        }

        // NavigationCompleted
        {
            let queue = Rc::clone(&self.pending_com);
            let proxy = self.proxy.clone();
            let handler = NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                queue
                    .borrow_mut()
                    .push(PendingComEvent::NavigationCompleted { tab_id, gen });
                let _ = proxy.send_event(UserEvent::DrainPendingCom);
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_NavigationCompleted(&handler, &mut token);
            }
        }

        // SourceChanged
        {
            let queue = Rc::clone(&self.pending_com);
            let proxy = self.proxy.clone();
            let shared_url = Arc::clone(&self.tabs[tab_idx].shared_url);
            let handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let mut uri_pwstr = PWSTR::null();
                    if unsafe { wv.Source(&mut uri_pwstr) }.is_ok() {
                        let url = take_pwstr(uri_pwstr);
                        if let Ok(mut g) = shared_url.write() {
                            *g = url.clone();
                        }
                        queue
                            .borrow_mut()
                            .push(PendingComEvent::SourceChanged { tab_id, gen, url });
                        let _ = proxy.send_event(UserEvent::DrainPendingCom);
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_SourceChanged(&handler, &mut token);
            }
        }

        // HistoryChanged
        {
            let queue = Rc::clone(&self.pending_com);
            let proxy = self.proxy.clone();
            let handler = HistoryChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let mut can_back = BOOL(0);
                    let mut can_forward = BOOL(0);
                    unsafe {
                        let _ = wv.CanGoBack(&mut can_back);
                        let _ = wv.CanGoForward(&mut can_forward);
                    }
                    queue.borrow_mut().push(PendingComEvent::HistoryChanged {
                        tab_id,
                        gen,
                        can_back: can_back.as_bool(),
                        can_forward: can_forward.as_bool(),
                    });
                    let _ = proxy.send_event(UserEvent::DrainPendingCom);
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_HistoryChanged(&handler, &mut token);
            }
        }

        // DocumentTitleChanged
        {
            let queue = Rc::clone(&self.pending_com);
            let proxy = self.proxy.clone();
            let handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let mut title_pwstr = PWSTR::null();
                    if unsafe { wv.DocumentTitle(&mut title_pwstr) }.is_ok() {
                        let title = take_pwstr(title_pwstr);
                        queue
                            .borrow_mut()
                            .push(PendingComEvent::TitleChanged { tab_id, gen, title });
                        let _ = proxy.send_event(UserEvent::DrainPendingCom);
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_DocumentTitleChanged(&handler, &mut token);
            }
        }

        // FaviconChanged
        if let Ok(wv15) = webview.cast::<ICoreWebView2_15>() {
            let queue = Rc::clone(&self.pending_com);
            let proxy = self.proxy.clone();
            let handler = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    if let Ok(wv15_inner) = wv.cast::<ICoreWebView2_15>() {
                        let mut fav_pwstr = PWSTR::null();
                        if unsafe { wv15_inner.FaviconUri(&mut fav_pwstr) }.is_ok() {
                            let favicon = take_pwstr(fav_pwstr);
                            queue
                                .borrow_mut()
                                .push(PendingComEvent::FaviconChanged { tab_id, gen, favicon });
                            let _ = proxy.send_event(UserEvent::DrainPendingCom);
                        }
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = wv15.add_FaviconChanged(&handler, &mut token);
            }
        }

        // Audio playing & Muted state (ICoreWebView2_8)
        if let Ok(wv8) = webview.cast::<ICoreWebView2_8>() {
            let queue_a = Rc::clone(&self.pending_com);
            let proxy_a = self.proxy.clone();
            let audio_handler =
                IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(wv) = sender {
                        if let Ok(inner) = wv.cast::<ICoreWebView2_8>() {
                            let mut playing = BOOL(0);
                            if unsafe { inner.IsDocumentPlayingAudio(&mut playing) }.is_ok() {
                                queue_a.borrow_mut().push(PendingComEvent::AudioChanged {
                                    tab_id,
                                    gen,
                                    audible: playing.as_bool(),
                                });
                                let _ = proxy_a.send_event(UserEvent::DrainPendingCom);
                            }
                        }
                    }
                    Ok(())
                }));
            let mut token_a = 0i64;
            unsafe {
                let _ = wv8.add_IsDocumentPlayingAudioChanged(&audio_handler, &mut token_a);
            }

            let queue_m = Rc::clone(&self.pending_com);
            let proxy_m = self.proxy.clone();
            let mute_handler = IsMutedChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    if let Ok(inner) = wv.cast::<ICoreWebView2_8>() {
                        let mut muted = BOOL(0);
                        if unsafe { inner.IsMuted(&mut muted) }.is_ok() {
                            queue_m.borrow_mut().push(PendingComEvent::MutedChanged {
                                tab_id,
                                gen,
                                muted: muted.as_bool(),
                            });
                            let _ = proxy_m.send_event(UserEvent::DrainPendingCom);
                        }
                    }
                }
                Ok(())
            }));
            let mut token_m = 0i64;
            unsafe {
                let _ = wv8.add_IsMutedChanged(&mute_handler, &mut token_m);
            }
        }

        // NewWindowRequested -> open cleanly in a new tab instead of popup window
        {
            let queue = Rc::clone(&self.pending_com);
            let proxy = self.proxy.clone();
            let handler = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri_pwstr = PWSTR::null();
                    if unsafe { args.Uri(&mut uri_pwstr) }.is_ok() {
                        let url = take_pwstr(uri_pwstr);
                        if !url.is_empty() {
                            unsafe {
                                let _ = args.SetHandled(true);
                            }
                            queue
                                .borrow_mut()
                                .push(PendingComEvent::NewWindowRequested { url });
                            let _ = proxy.send_event(UserEvent::DrainPendingCom);
                        }
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_NewWindowRequested(&handler, &mut token);
            }
        }

        // DownloadStarting (ICoreWebView2_4)
        if let Ok(wv4) = webview.cast::<ICoreWebView2_4>() {
            let queue = Rc::clone(&self.pending_com);
            let proxy = self.proxy.clone();
            let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                unsafe {
                    let _ = args.SetHandled(true);
                }
                let Ok(op) = (unsafe { args.DownloadOperation() }) else {
                    return Ok(());
                };
                let mut uri_pwstr = PWSTR::null();
                let url = if unsafe { op.Uri(&mut uri_pwstr) }.is_ok() {
                    take_pwstr(uri_pwstr)
                } else {
                    String::new()
                };
                let mut path_pwstr = PWSTR::null();
                let save_path = if unsafe { args.ResultFilePath(&mut path_pwstr) }.is_ok() {
                    take_pwstr(path_pwstr)
                } else {
                    String::new()
                };
                let filename = Path::new(&save_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("indirilen-dosya")
                    .to_string();
                let mut total = 0i64;
                unsafe {
                    let _ = op.TotalBytesToReceive(&mut total);
                }
                let seq = DOWNLOAD_SEQ.fetch_add(1, Ordering::Relaxed);
                let id = format!("dl-{}-{seq}", Utc::now().timestamp_millis());

                // Hook progress & state changes on the download operation.
                let q_bytes = Rc::clone(&queue);
                let p_bytes = proxy.clone();
                let id_bytes = id.clone();
                let bytes_handler =
                    BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
                        if let Some(op_inner) = sender {
                            let mut recv = 0i64;
                            let mut tot = 0i64;
                            let mut st = COREWEBVIEW2_DOWNLOAD_STATE(0);
                            unsafe {
                                let _ = op_inner.BytesReceived(&mut recv);
                                let _ = op_inner.TotalBytesToReceive(&mut tot);
                                let _ = op_inner.State(&mut st);
                            }
                            q_bytes.borrow_mut().push(PendingComEvent::DownloadUpdated {
                                id: id_bytes.clone(),
                                received_bytes: recv.max(0) as u64,
                                total_bytes: tot.max(0) as u64,
                                state: download_state_label(st).to_string(),
                            });
                            let _ = p_bytes.send_event(UserEvent::DrainPendingCom);
                        }
                        Ok(())
                    }));
                let mut tok_b = 0i64;
                unsafe {
                    let _ = op.add_BytesReceivedChanged(&bytes_handler, &mut tok_b);
                }

                let q_state = Rc::clone(&queue);
                let p_state = proxy.clone();
                let id_state = id.clone();
                let state_handler = StateChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(op_inner) = sender {
                        let mut recv = 0i64;
                        let mut tot = 0i64;
                        let mut st = COREWEBVIEW2_DOWNLOAD_STATE(0);
                        unsafe {
                            let _ = op_inner.BytesReceived(&mut recv);
                            let _ = op_inner.TotalBytesToReceive(&mut tot);
                            let _ = op_inner.State(&mut st);
                        }
                        q_state.borrow_mut().push(PendingComEvent::DownloadUpdated {
                            id: id_state.clone(),
                            received_bytes: recv.max(0) as u64,
                            total_bytes: tot.max(0) as u64,
                            state: download_state_label(st).to_string(),
                        });
                        let _ = p_state.send_event(UserEvent::DrainPendingCom);
                    }
                    Ok(())
                }));
                let mut tok_s = 0i64;
                unsafe {
                    let _ = op.add_StateChanged(&state_handler, &mut tok_s);
                }

                let item = DownloadItem {
                    id,
                    filename,
                    url,
                    save_path,
                    received_bytes: 0,
                    total_bytes: total.max(0) as u64,
                    state: "in_progress".to_string(),
                    started_at: Utc::now().timestamp(),
                };
                queue.borrow_mut().push(PendingComEvent::DownloadStarted {
                    item,
                    operation: op,
                });
                let _ = proxy.send_event(UserEvent::DrainPendingCom);
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = wv4.add_DownloadStarting(&handler, &mut token);
            }
        }

        let pending_nav = {
            let tab = &mut self.tabs[tab_idx];
            tab.creating = false;
            tab.controller = Some(controller);
            tab.webview = Some(webview.clone());
            if tab.muted {
                if let Ok(wv8) = webview.cast::<ICoreWebView2_8>() {
                    unsafe {
                        let _ = wv8.SetIsMuted(true);
                    }
                }
            }
            tab.pending_navigate.take()
        };

        if let Some(url) = pending_nav {
            let h = HSTRING::from(&url);
            unsafe {
                let _ = webview.Navigate(&h);
            }
        }

        self.sync_active_tab_visibility_and_bounds();
        self.push_state();
    }

    fn inject_cosmetic_adblock(&self, tab_id: u64) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let Some(wv) = tab.webview.as_ref() else {
            return;
        };
        if is_internal_url(&tab.url) {
            return;
        }
        let script = self
            .adblock
            .read()
            .ok()
            .and_then(|eng| eng.cosmetic_script_for_host(&tab.url));
        if let Some(js) = script {
            let h = HSTRING::from(js);
            unsafe {
                let _ = wv.ExecuteScript(&h, None);
            }
        }
    }

    pub fn drain_pending_com(&mut self) {
        let events: Vec<PendingComEvent> = self.pending_com.borrow_mut().drain(..).collect();
        if events.is_empty() {
            return;
        }

        let mut should_push = false;

        for ev in events {
            match ev {
                PendingComEvent::TabControllerCreated {
                    tab_id,
                    gen,
                    result,
                } => {
                    let gen_matches = self
                        .tabs
                        .iter()
                        .any(|t| t.id == tab_id && t.webview_gen == gen);
                    if !gen_matches {
                        if let Ok(ctrl) = result {
                            unsafe {
                                let _ = ctrl.Close();
                            }
                        }
                        continue;
                    }
                    match result {
                        Ok(ctrl) => self.attach_tab_controller(tab_id, gen, ctrl),
                        Err(e) => {
                            if let Some(tab) = self
                                .tabs
                                .iter_mut()
                                .find(|t| t.id == tab_id && t.webview_gen == gen)
                            {
                                tab.creating = false;
                                tab.loading = false;
                            }
                            self.send_toast(&format!("WebView2 hatası: {e}"), "error");
                            should_push = true;
                        }
                    }
                }
                PendingComEvent::NavigationStarting { tab_id, gen, url } => {
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == tab_id && t.webview_gen == gen)
                    {
                        tab.url = url;
                        tab.loading = true;
                        tab.blocked_count = 0;
                        should_push = true;
                    }
                }
                PendingComEvent::DomContentLoaded { tab_id, gen } => {
                    if self
                        .tabs
                        .iter()
                        .any(|t| t.id == tab_id && t.webview_gen == gen)
                    {
                        self.inject_cosmetic_adblock(tab_id);
                    }
                }
                PendingComEvent::NavigationCompleted { tab_id, gen } => {
                    if !self
                        .tabs
                        .iter()
                        .any(|t| t.id == tab_id && t.webview_gen == gen)
                    {
                        continue;
                    }
                    self.inject_cosmetic_adblock(tab_id);
                    let mut visit_record: Option<(String, String)> = None;
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == tab_id && t.webview_gen == gen)
                    {
                        tab.loading = false;
                        if !is_internal_url(&tab.url) {
                            visit_record = Some((tab.url.clone(), tab.title.clone()));
                        }
                        should_push = true;
                    }
                    if let Some((u, t)) = visit_record {
                        if !self.incognito {
                            self.store.record_visit(&u, &t);
                            self.save_store();
                        }
                    }
                }
                PendingComEvent::SourceChanged { tab_id, gen, url } => {
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == tab_id && t.webview_gen == gen)
                    {
                        tab.url = url;
                        should_push = true;
                    }
                }
                PendingComEvent::HistoryChanged {
                    tab_id,
                    gen,
                    can_back,
                    can_forward,
                } => {
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == tab_id && t.webview_gen == gen)
                    {
                        tab.can_go_back = can_back;
                        tab.can_go_forward = can_forward;
                        should_push = true;
                    }
                }
                PendingComEvent::TitleChanged { tab_id, gen, title } => {
                    let mut update_history: Option<(String, String)> = None;
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == tab_id && t.webview_gen == gen)
                    {
                        if !title.trim().is_empty() {
                            tab.title = title.clone();
                            if !is_internal_url(&tab.url) {
                                update_history = Some((tab.url.clone(), title));
                            }
                            should_push = true;
                        }
                    }
                    if let Some((url, title)) = update_history {
                        if !self.incognito {
                            if let Some(entry) =
                                self.store.history.iter_mut().find(|h| h.url == url)
                            {
                                entry.title = title;
                            }
                        }
                    }
                }
                PendingComEvent::FaviconChanged {
                    tab_id,
                    gen,
                    favicon,
                } => {
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == tab_id && t.webview_gen == gen)
                    {
                        tab.favicon = favicon;
                        should_push = true;
                    }
                }
                PendingComEvent::AudioChanged {
                    tab_id,
                    gen,
                    audible,
                } => {
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == tab_id && t.webview_gen == gen)
                    {
                        tab.audible = audible;
                        should_push = true;
                    }
                }
                PendingComEvent::MutedChanged { tab_id, gen, muted } => {
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == tab_id && t.webview_gen == gen)
                    {
                        tab.muted = muted;
                        should_push = true;
                    }
                }
                PendingComEvent::NewWindowRequested { url } => {
                    let id = self.create_tab_entry(&url, false, false);
                    self.activate_tab(id);
                }
                PendingComEvent::AdBlocked { tab_id, gen } => {
                    let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == tab_id && t.webview_gen == gen)
                    else {
                        continue;
                    };
                    self.total_blocked = self.total_blocked.saturating_add(1);
                    tab.blocked_count = tab.blocked_count.saturating_add(1);
                    let tab_blocked = tab.blocked_count;
                    // Coalesce high-frequency adblock counters via lightweight delta (throttled ~200ms).
                    self.state_dirty = true;
                    let now = Instant::now();
                    let can_emit = self
                        .last_adblock_emit
                        .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(DELTA_THROTTLE_MS));
                    if can_emit && tab_id == self.active_tab_id {
                        self.last_adblock_emit = Some(now);
                        self.send_adblock_delta(tab_id, tab_blocked, self.total_blocked);
                    }
                }
                PendingComEvent::TabSuspended {
                    tab_id,
                    gen,
                    success,
                } => {
                    let mut resumed_active = false;
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == tab_id && t.webview_gen == gen)
                    {
                        tab.suspending = false;
                        if success {
                            if tab.id == self.active_tab_id {
                                // Race resolved: user activated this tab while TrySuspend was in-flight.
                                if let Some(wv) = tab.webview.as_ref() {
                                    if let Ok(wv3) = wv.cast::<ICoreWebView2_3>() {
                                        unsafe {
                                            let _ = wv3.Resume();
                                        }
                                    }
                                }
                                tab.sleeping = false;
                                resumed_active = true;
                                should_push = true;
                            } else {
                                tab.sleeping = true;
                                should_push = true;
                            }
                        }
                    }
                    if resumed_active {
                        self.sync_active_tab_visibility_and_bounds();
                    }
                }
                PendingComEvent::DownloadStarted { item, operation } => {
                    let fname = item.filename.clone();
                    self.active_downloads.insert(item.id.clone(), operation);
                    self.store.upsert_download(item);
                    self.save_store();
                    self.send_toast(&format!("İndirme başladı: {fname}"), "info");
                    should_push = true;
                }
                PendingComEvent::DownloadUpdated {
                    id,
                    received_bytes,
                    total_bytes,
                    state,
                } => {
                    let mut progress_delta: Option<(String, u64, u64, String)> = None;
                    if let Some(existing) = self.store.downloads.iter_mut().find(|d| d.id == id) {
                        existing.received_bytes = received_bytes;
                        if total_bytes > 0 {
                            existing.total_bytes = total_bytes;
                        }
                        let became_done = existing.state != "completed" && state == "completed";
                        let terminal = state == "completed" || state == "interrupted";
                        let fname = existing.filename.clone();
                        let tot = existing.total_bytes;
                        existing.state = state.clone();
                        if terminal {
                            self.active_downloads.remove(&id);
                            self.save_store();
                            should_push = true;
                        } else {
                            self.state_dirty = true;
                            let now = Instant::now();
                            let can_emit = self.last_download_emit.is_none_or(|t| {
                                now.duration_since(t) >= Duration::from_millis(DELTA_THROTTLE_MS)
                            });
                            if can_emit {
                                self.last_download_emit = Some(now);
                                progress_delta = Some((id, received_bytes, tot, state));
                            }
                        }
                        if became_done {
                            self.send_toast(&format!("İndirme tamamlandı: {fname}"), "success");
                        }
                    }
                    if let Some((dl_id, recv, tot, st)) = progress_delta {
                        self.send_download_delta(&dl_id, recv, tot, &st);
                    }
                }
                PendingComEvent::ExtensionsListLoaded { extensions } => {
                    self.apply_loaded_extensions(extensions);
                    should_push = true;
                }
                PendingComEvent::ExtensionAdded { path, result } => {
                    self.cws_installing = None;
                    match result {
                        Ok(ext) => {
                            let mut id_pw = PWSTR::null();
                            if unsafe { ext.Id(&mut id_pw) }.is_ok() {
                                let ext_id = take_pwstr(id_pw);
                                if !ext_id.is_empty() {
                                    self.ext_path_map.insert(ext_id, path.clone());
                                    if !self.incognito {
                                        save_extension_path_map(&self.data_dir, &self.ext_path_map);
                                    }
                                }
                            }
                            let mut name_pw = PWSTR::null();
                            let name = if unsafe { ext.Name(&mut name_pw) }.is_ok() {
                                take_pwstr(name_pw)
                            } else {
                                path.file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("Uzantı")
                                    .to_string()
                            };
                            self.send_toast(&format!("Uzantı kuruldu: {name}"), "success");
                            self.refresh_extensions();
                        }
                        Err(e) => {
                            self.send_toast(&format!("Uzantı yüklenemedi: {e}"), "error");
                        }
                    }
                    should_push = true;
                }
                PendingComEvent::ExtensionActionDone {
                    toast,
                    refresh,
                    removed_ext_id,
                } => {
                    if let Some(ext_id) = removed_ext_id {
                        if self.ext_path_map.remove(&ext_id).is_some() && !self.incognito {
                            save_extension_path_map(&self.data_dir, &self.ext_path_map);
                        }
                    }
                    if let Some((msg, lvl)) = toast {
                        self.send_toast(&msg, &lvl);
                    }
                    if refresh {
                        self.refresh_extensions();
                    }
                    should_push = true;
                }
            }
        }

        if should_push {
            self.push_state();
        }
    }

    pub fn handle_cws_install_finished(
        &mut self,
        _ext_id: String,
        result: Result<InstalledExtension, String>,
    ) {
        match result {
            Ok(ext) => {
                self.disk_ext_by_name
                    .insert(ext.name.to_ascii_lowercase(), ext.clone());
                self.add_browser_extension_from_path(ext.path);
            }
            Err(err) => {
                self.cws_installing = None;
                self.send_toast(&format!("CRX indirme hatası: {err}"), "error");
                self.push_state();
            }
        }
    }

    fn refresh_extensions(&mut self) {
        let disk_exts = scan_installed_extensions(&self.extensions_dir);
        self.disk_ext_by_path.clear();
        self.disk_ext_by_name.clear();
        for ext in &disk_exts {
            self.disk_ext_by_path
                .insert(normalize_path_key(&ext.path), ext.clone());
            self.disk_ext_by_name
                .insert(ext.name.to_ascii_lowercase(), ext.clone());
        }

        let Some(profile7) = self.profile7.as_ref() else {
            self.loaded_extensions = disk_exts
                .into_iter()
                .map(|e| ExtensionUiItem {
                    id: e.id,
                    name: e.name,
                    version: e.version,
                    description: e.description,
                    path: e.path.display().to_string(),
                    enabled: e.enabled,
                })
                .collect();
            return;
        };

        let queue = Rc::clone(&self.pending_com);
        let proxy = self.proxy.clone();
        let handler =
            ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list| {
                let mut items = Vec::new();
                if hr.is_ok() {
                    if let Some(list) = list {
                        items = collect_extension_list(&list);
                    }
                }
                queue
                    .borrow_mut()
                    .push(PendingComEvent::ExtensionsListLoaded { extensions: items });
                let _ = proxy.send_event(UserEvent::DrainPendingCom);
                Ok(())
            }));
        unsafe {
            let _ = profile7.GetBrowserExtensions(&handler);
        }
    }

    fn apply_loaded_extensions(&mut self, extensions: Vec<ICoreWebView2BrowserExtension>) {
        self.ext_handles.clear();
        let mut ui_items = Vec::new();
        let mut loaded_names: HashSet<String> = HashSet::new();
        let mut loaded_paths: HashSet<String> = HashSet::new();

        for ext in extensions {
            let mut id_pw = PWSTR::null();
            let mut name_pw = PWSTR::null();
            let mut enabled_b = BOOL(1);
            let id = if unsafe { ext.Id(&mut id_pw) }.is_ok() {
                take_pwstr(id_pw)
            } else {
                continue;
            };
            let name = if unsafe { ext.Name(&mut name_pw) }.is_ok() {
                take_pwstr(name_pw)
            } else {
                id.clone()
            };
            unsafe {
                let _ = ext.IsEnabled(&mut enabled_b);
            }

            let key = name.to_ascii_lowercase();
            loaded_names.insert(key.clone());

            // Prefer persisted ext_id -> disk_path mapping (i18n-safe), falling back to folder/name match.
            let mapped_meta: Option<InstalledExtension> = self
                .ext_path_map
                .get(&id)
                .and_then(|p| {
                    let norm = normalize_path_key(p);
                    self.disk_ext_by_path
                        .get(&norm)
                        .cloned()
                        .or_else(|| read_extension_manifest(p, &id).ok())
                })
                .or_else(|| self.disk_ext_by_name.get(&key).cloned());

            if let Some(meta) = mapped_meta.as_ref() {
                loaded_paths.insert(normalize_path_key(&meta.path));
            }

            ui_items.push(ExtensionUiItem {
                id: id.clone(),
                name,
                version: mapped_meta
                    .as_ref()
                    .map(|m| m.version.clone())
                    .unwrap_or_default(),
                description: mapped_meta
                    .as_ref()
                    .map(|m| m.description.clone())
                    .unwrap_or_default(),
                path: mapped_meta
                    .as_ref()
                    .map(|m| m.path.display().to_string())
                    .unwrap_or_default(),
                enabled: enabled_b.as_bool(),
            });
            self.ext_handles.insert(id, ext);
        }

        self.loaded_extensions = ui_items;

        // On first load, auto-register any unpacked folders in extensions_dir not yet registered.
        if !self.auto_loaded_disk_exts && !self.incognito {
            self.auto_loaded_disk_exts = true;
            let missing_paths: Vec<PathBuf> = self
                .disk_ext_by_path
                .values()
                .filter(|m| {
                    !loaded_paths.contains(&normalize_path_key(&m.path))
                        && !loaded_names.contains(&m.name.to_ascii_lowercase())
                })
                .map(|m| m.path.clone())
                .collect();
            for p in missing_paths {
                self.add_browser_extension_from_path(p);
            }
        }
    }

    fn add_browser_extension_from_path(&mut self, path: PathBuf) {
        let Some(profile7) = self.profile7.as_ref() else {
            self.cws_installing = None;
            self.send_toast(
                "WebView2 uzantı profili bu çalışma zamanında kullanılamıyor",
                "error",
            );
            self.push_state();
            return;
        };

        let path_h = HSTRING::from(path.as_os_str());
        let queue = Rc::clone(&self.pending_com);
        let proxy = self.proxy.clone();
        let path_for_cb = path.clone();

        let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(
            move |hr, ext| {
                let result = match (hr, ext) {
                    (Ok(()), Some(e)) => Ok(e),
                    (Err(e), _) => Err(format!("{e}")),
                    (Ok(()), None) => Err("Uzantı nesnesi döndürülmedi".to_string()),
                };
                queue.borrow_mut().push(PendingComEvent::ExtensionAdded {
                    path: path_for_cb,
                    result,
                });
                let _ = proxy.send_event(UserEvent::DrainPendingCom);
                Ok(())
            },
        ));

        let add_res = unsafe { profile7.AddBrowserExtension(&path_h, &handler) };
        if let Err(e) = add_res {
            self.cws_installing = None;
            self.send_toast(&format!("Uzantı eklenemedi: {e}"), "error");
            self.push_state();
        }
    }

    pub fn handle_shortcut(&mut self, action: ShortcutAction, window: &Window) -> bool {
        match action {
            ShortcutAction::NewTab => {
                let id = self.create_tab_entry("rust://newtab", false, false);
                self.activate_tab(id);
                window.set_focus();
                unsafe {
                    let _ = self
                        .shell_controller
                        .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
                self.send_ui_action("focusOmnibox");
            }
            ShortcutAction::CloseActiveTab => {
                let id = self.active_tab_id;
                if self.close_tab(id) {
                    return true;
                }
            }
            ShortcutAction::ReopenClosedTab => self.reopen_closed_tab(),
            ShortcutAction::FocusOmnibox => {
                window.set_focus();
                unsafe {
                    let _ = self
                        .shell_controller
                        .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
                self.send_ui_action("focusOmnibox");
            }
            ShortcutAction::Reload => self.reload_or_stop_active(),
            ShortcutAction::BookmarkPage => self.toggle_bookmark_for_active(None, None),
            ShortcutAction::OpenHistory => {
                let id = self.create_tab_entry("rust://history", false, false);
                self.activate_tab(id);
            }
            ShortcutAction::OpenDownloads => {
                let id = self.create_tab_entry("rust://downloads", false, false);
                self.activate_tab(id);
            }
            ShortcutAction::OpenFind => {
                window.set_focus();
                unsafe {
                    let _ = self
                        .shell_controller
                        .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
                self.send_ui_action("openFind");
            }
            ShortcutAction::ToggleBookmarksBar => {
                let next_mode = if self.store.settings.bookmarks_bar_mode == BookmarksBarMode::Hidden
                {
                    BookmarksBarMode::Always
                } else {
                    BookmarksBarMode::Hidden
                };
                self.store.settings.bookmarks_bar_mode = next_mode;
                self.store.settings.show_bookmarks_bar = next_mode != BookmarksBarMode::Hidden;
                self.save_store();
                self.push_state();
            }
            ShortcutAction::OpenIncognito => spawn_incognito_window(None),
            ShortcutAction::NextTab => self.cycle_tab(1),
            ShortcutAction::PrevTab => self.cycle_tab(-1),
            ShortcutAction::SwitchTabIndex(idx) => {
                if idx == 8 {
                    if let Some(last) = self.tabs.last() {
                        let id = last.id;
                        self.activate_tab(id);
                    }
                } else if let Some(tab) = self.tabs.get(idx) {
                    let id = tab.id;
                    self.activate_tab(id);
                }
            }
            ShortcutAction::ZoomIn => self.adjust_active_zoom(0.1),
            ShortcutAction::ZoomOut => self.adjust_active_zoom(-0.1),
            ShortcutAction::ZoomReset => self.set_active_zoom(1.0),
            ShortcutAction::OpenDevTools => self.open_active_devtools(),
            ShortcutAction::GoBack => self.go_back_active(),
            ShortcutAction::GoForward => self.go_forward_active(),
        }
        false
    }

    /// Returns `true` if the application should exit.
    pub fn handle_chrome_message(&mut self, raw: &str, window: &Window) -> bool {
        let Ok(cmd) = serde_json::from_str::<ChromeCommand>(raw) else {
            return false;
        };

        match cmd {
            ChromeCommand::UiReady => {
                self.ui_ready = true;
                self.push_state();
            }
            ChromeCommand::WindowDrag => {
                let _ = window.drag_window();
            }
            ChromeCommand::WindowMinimize => {
                window.set_minimized(true);
            }
            ChromeCommand::WindowMaximizeToggle => {
                let next = !window.is_maximized();
                window.set_maximized(next);
                self.maximized = next;
                self.push_state();
            }
            ChromeCommand::WindowClose => {
                self.save_session_on_exit();
                return true;
            }
            ChromeCommand::WindowResize { direction } => {
                if !window.is_maximized() {
                    if let Some(dir) = parse_resize_direction(&direction) {
                        let _ = window.drag_resize_window(dir);
                    }
                }
            }
            ChromeCommand::OpenIncognitoWindow => {
                spawn_incognito_window(None);
            }
            ChromeCommand::OpenUrlInIncognito { url } => {
                let trimmed = url.trim();
                if !trimmed.is_empty() && !trimmed.starts_with('-') {
                    let resolved = resolve_omnibox_input(trimmed, self.store.settings.search_engine);
                    spawn_incognito_window(Some(&resolved));
                }
            }
            ChromeCommand::LayoutRect {
                x,
                y,
                width,
                height,
                overlay_open,
            } => {
                self.content_rect = LogicalRect {
                    x: x.max(0.0),
                    y: y.max(0.0),
                    width: width.max(0.0),
                    height: height.max(0.0),
                };
                self.overlay_open = overlay_open;
                self.sync_active_tab_visibility_and_bounds();
            }
            ChromeCommand::NewTab { url, activate } => {
                let target = url
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| resolve_omnibox_input(&s, self.store.settings.search_engine))
                    .unwrap_or_else(|| "rust://newtab".to_string());
                let id = self.create_tab_entry(&target, false, false);
                if activate.unwrap_or(true) {
                    self.activate_tab(id);
                } else {
                    if !is_internal_url(&target) {
                        self.ensure_tab_webview_and_navigate(id, target);
                    }
                    self.push_state();
                }
            }
            ChromeCommand::SwitchTab { id } => {
                self.activate_tab(id);
            }
            ChromeCommand::CloseTab { id } => {
                if self.close_tab(id) {
                    return true;
                }
            }
            ChromeCommand::ReopenClosedTab => {
                self.reopen_closed_tab();
            }
            ChromeCommand::PinTab { id } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                    tab.pinned = !tab.pinned;
                }
                // Keep pinned tabs ordered before unpinned tabs like Chrome.
                self.tabs.sort_by_key(|t| !t.pinned);
                self.push_state();
            }
            ChromeCommand::MuteTab { id } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                    tab.muted = !tab.muted;
                    if let Some(wv) = tab.webview.as_ref() {
                        if let Ok(wv8) = wv.cast::<ICoreWebView2_8>() {
                            unsafe {
                                let _ = wv8.SetIsMuted(tab.muted);
                            }
                        }
                    }
                }
                self.push_state();
            }
            ChromeCommand::DuplicateTab { id } => {
                if let Some((url, pinned)) = self
                    .tabs
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| (t.url.clone(), t.pinned))
                {
                    let new_id = self.create_tab_entry(&url, pinned, false);
                    self.activate_tab(new_id);
                }
            }
            ChromeCommand::ToggleSplitView { secondary_tab_id } => {
                self.toggle_split_view(secondary_tab_id);
            }
            ChromeCommand::SwapSplitTabs => {
                if let Some(sid) = self.split_tab_id {
                    if sid != self.active_tab_id && self.tabs.iter().any(|t| t.id == sid) {
                        self.activate_tab(sid);
                    }
                }
            }
            ChromeCommand::SetSplitRatio { ratio } => {
                self.split_ratio = ratio.clamp(0.25, 0.75);
                self.sync_active_tab_visibility_and_bounds();
                self.push_state();
            }
            ChromeCommand::SleepBackgroundTabs => {
                self.sleep_background_tabs_now();
            }
            ChromeCommand::Navigate { input } => {
                let resolved = resolve_omnibox_input(&input, self.store.settings.search_engine);
                let active = self.active_tab_id;
                self.navigate_tab(active, resolved);
            }
            ChromeCommand::GoBack => self.go_back_active(),
            ChromeCommand::GoForward => self.go_forward_active(),
            ChromeCommand::ReloadOrStop => self.reload_or_stop_active(),
            ChromeCommand::GoHome => {
                let active = self.active_tab_id;
                self.navigate_tab(active, "rust://newtab".to_string());
            }
            ChromeCommand::ZoomDelta { delta } => self.adjust_active_zoom(delta),
            ChromeCommand::ZoomReset => self.set_active_zoom(1.0),
            ChromeCommand::OpenDevTools => self.open_active_devtools(),
            ChromeCommand::FindInPage { query, backwards } => {
                self.find_in_active_page(&query, backwards);
            }
            ChromeCommand::ClearFind => {
                self.clear_find_in_active_page();
            }
            ChromeCommand::SetAdblockEnabled { enabled } => {
                self.store.settings.adblock_enabled = enabled;
                self.sync_adblock_engine();
                self.save_store();
                self.push_state();
            }
            ChromeCommand::ToggleSiteWhitelist { host } => {
                if let Some(norm) = normalize_host(&host) {
                    if let Some(pos) = self
                        .store
                        .settings
                        .adblock_whitelist
                        .iter()
                        .position(|h| normalize_host(h).as_deref() == Some(norm.as_str()))
                    {
                        self.store.settings.adblock_whitelist.remove(pos);
                    } else {
                        self.store.settings.adblock_whitelist.push(norm);
                    }
                    self.sync_adblock_engine();
                    self.save_store();
                    self.push_state();
                }
            }
            ChromeCommand::AddWhitelistHost { host } => {
                if let Some(norm) = normalize_host(&host) {
                    if !self
                        .store
                        .settings
                        .adblock_whitelist
                        .iter()
                        .any(|h| normalize_host(h).as_deref() == Some(norm.as_str()))
                    {
                        self.store.settings.adblock_whitelist.push(norm);
                        self.sync_adblock_engine();
                        self.save_store();
                        self.push_state();
                    }
                }
            }
            ChromeCommand::RemoveWhitelistHost { host } => {
                let target = normalize_host(&host).unwrap_or(host);
                self.store
                    .settings
                    .adblock_whitelist
                    .retain(|h| normalize_host(h).as_deref() != Some(target.as_str()));
                self.sync_adblock_engine();
                self.save_store();
                self.push_state();
            }
            ChromeCommand::AddCustomDomain { domain } => {
                if let Some(norm) = normalize_host(&domain) {
                    if !self
                        .store
                        .settings
                        .adblock_custom_domains
                        .iter()
                        .any(|d| normalize_host(d).as_deref() == Some(norm.as_str()))
                    {
                        self.store.settings.adblock_custom_domains.push(norm);
                        self.sync_adblock_engine();
                        self.save_store();
                        self.push_state();
                    }
                }
            }
            ChromeCommand::RemoveCustomDomain { domain } => {
                let target = normalize_host(&domain).unwrap_or(domain);
                self.store
                    .settings
                    .adblock_custom_domains
                    .retain(|d| normalize_host(d).as_deref() != Some(target.as_str()));
                self.sync_adblock_engine();
                self.save_store();
                self.push_state();
            }
            ChromeCommand::UpdateSettings { mut settings } => {
                let prev = &self.store.settings;
                sync_bookmarks_bar_settings(prev, &mut settings);
                let theme_changed = prev.theme != settings.theme;
                self.store.settings = settings;
                self.sync_adblock_engine();
                if theme_changed {
                    apply_window_theme(self.hwnd, self.store.settings.theme);
                    self.apply_controller_background_theme();
                }
                self.save_store();
                self.push_state();
            }
            ChromeCommand::ToggleBookmark { url, title } => {
                self.toggle_bookmark_for_active(url, title);
            }
            ChromeCommand::AddBookmark { url, title, folder } => {
                let trimmed_url = url.trim();
                if trimmed_url.is_empty() {
                    self.send_toast("Geçerli bir URL girin", "error");
                } else {
                    let resolved = if trimmed_url.contains("://") {
                        trimmed_url.to_string()
                    } else {
                        format!("https://{trimmed_url}")
                    };
                    let _ = self.store.add_bookmark(&resolved, &title, &folder);
                    self.save_store();
                    self.send_toast("Yer imi eklendi", "success");
                    self.push_state();
                }
            }
            ChromeCommand::UpdateBookmark {
                id,
                title,
                url,
                folder,
            } => {
                let clean_url = url.trim();
                let resolved = if clean_url.is_empty() || clean_url.contains("://") {
                    clean_url.to_string()
                } else {
                    format!("https://{clean_url}")
                };
                if self.store.update_bookmark(&id, &title, &resolved, &folder) {
                    self.save_store();
                    self.send_toast("Yer imi güncellendi", "success");
                    self.push_state();
                }
            }
            ChromeCommand::DeleteBookmark { id } => {
                if self.store.delete_bookmark(&id) {
                    self.save_store();
                    self.send_toast("Yer imi silindi", "info");
                    self.push_state();
                }
            }
            ChromeCommand::MoveBookmark { id, delta } => {
                if self.store.move_bookmark(&id, delta) {
                    self.save_store();
                    self.push_state();
                }
            }
            ChromeCommand::RenameBookmarkFolder { old_name, new_name } => {
                let moved = self.store.rename_bookmark_folder(&old_name, &new_name);
                if moved > 0 {
                    self.save_store();
                    self.send_toast("Klasör yeniden adlandırıldı", "success");
                    self.push_state();
                }
            }
            ChromeCommand::ClearBookmarks => {
                self.store.clear_bookmarks();
                self.save_store();
                self.send_toast("Tüm yer imleri silindi", "info");
                self.push_state();
            }
            ChromeCommand::ImportChromeData => {
                self.import_chrome_data();
            }
            ChromeCommand::ExportBookmarksHtml => {
                self.export_bookmarks_html();
            }
            ChromeCommand::ClearHistory => {
                self.store.clear_history();
                self.save_store();
                self.send_toast("Tarama geçmişi temizlendi", "success");
                self.push_state();
            }
            ChromeCommand::OpenDownload { path } => {
                if let Some(verified) = find_registered_download_path(&self.store.downloads, &path)
                {
                    open_file_native(self.hwnd, verified);
                }
            }
            ChromeCommand::ShowDownloadInFolder { path } => {
                if let Some(verified) = find_registered_download_path(&self.store.downloads, &path)
                {
                    let _ = Command::new("explorer")
                        .raw_arg(format_explorer_select_arg(verified))
                        .spawn();
                }
            }
            ChromeCommand::ClearDownloads => {
                self.store.clear_downloads();
                self.save_store();
                self.push_state();
            }
            ChromeCommand::InstallCwsExtension { ext_id } => {
                if self.cws_installing.is_some() {
                    return false;
                }
                self.cws_installing = Some(ext_id.clone());
                self.push_state();
                let ext_root = self.extensions_dir.clone();
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let result = download_and_unpack_cws(&ext_id, &ext_root);
                    let _ = proxy.send_event(UserEvent::CwsInstallFinished { ext_id, result });
                });
            }
            ChromeCommand::PickUnpackedExtension => {
                if let Some(folder) = pick_folder_dialog(self.hwnd) {
                    self.load_unpacked_extension_dir(folder);
                }
            }
            ChromeCommand::LoadUnpackedExtensionPath { path } => {
                let trimmed = path.trim();
                if !trimmed.is_empty() {
                    self.load_unpacked_extension_dir(PathBuf::from(trimmed));
                }
            }
            ChromeCommand::ToggleExtension { id, enabled } => {
                if let Some(ext) = self.ext_handles.get(&id) {
                    let queue = Rc::clone(&self.pending_com);
                    let proxy = self.proxy.clone();
                    let handler = BrowserExtensionEnableCompletedHandler::create(Box::new(
                        move |hr| {
                            let toast = if hr.is_ok() {
                                None
                            } else {
                                Some(("Uzantı durumu değiştirilemedi".to_string(), "error".to_string()))
                            };
                            queue.borrow_mut().push(PendingComEvent::ExtensionActionDone {
                                toast,
                                refresh: true,
                                removed_ext_id: None,
                            });
                            let _ = proxy.send_event(UserEvent::DrainPendingCom);
                            Ok(())
                        },
                    ));
                    unsafe {
                        let _ = ext.Enable(enabled, &handler);
                    }
                }
            }
            ChromeCommand::RemoveExtension { id } => {
                let disk_path = self
                    .ext_path_map
                    .get(&id)
                    .cloned()
                    .or_else(|| {
                        self.loaded_extensions
                            .iter()
                            .find(|e| e.id == id)
                            .map(|e| PathBuf::from(&e.path))
                    })
                    .filter(|p| !p.as_os_str().is_empty() && p.starts_with(&self.extensions_dir));

                if let Some(ext) = self.ext_handles.get(&id) {
                    let queue = Rc::clone(&self.pending_com);
                    let proxy = self.proxy.clone();
                    let removed_id = id.clone();
                    let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(
                        move |hr| {
                            if hr.is_ok() {
                                if let Some(p) = disk_path {
                                    let _ = std::fs::remove_dir_all(p);
                                }
                            }
                            let toast = if hr.is_ok() {
                                Some(("Uzantı kaldırıldı".to_string(), "info".to_string()))
                            } else {
                                Some(("Uzantı kaldırılamadı".to_string(), "error".to_string()))
                            };
                            queue.borrow_mut().push(PendingComEvent::ExtensionActionDone {
                                toast,
                                refresh: true,
                                removed_ext_id: hr.is_ok().then_some(removed_id),
                            });
                            let _ = proxy.send_event(UserEvent::DrainPendingCom);
                            Ok(())
                        },
                    ));
                    unsafe {
                        let _ = ext.Remove(&handler);
                    }
                } else {
                    if let Some(p) = disk_path {
                        let _ = std::fs::remove_dir_all(p);
                    }
                    if self.ext_path_map.remove(&id).is_some() && !self.incognito {
                        save_extension_path_map(&self.data_dir, &self.ext_path_map);
                    }
                    self.refresh_extensions();
                    self.push_state();
                }
            }
            ChromeCommand::RefreshExtensions => {
                self.refresh_extensions();
            }
        }
        false
    }

    fn load_unpacked_extension_dir(&mut self, dir: PathBuf) {
        let folder_name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unpacked-ext");
        match read_extension_manifest(&dir, folder_name) {
            Ok(ext) => {
                self.disk_ext_by_name
                    .insert(ext.name.to_ascii_lowercase(), ext);
                self.add_browser_extension_from_path(dir);
            }
            Err(e) => {
                self.send_toast(&format!("Geçersiz uzantı klasörü: {e}"), "error");
            }
        }
    }

    /// Closes a tab; returns `true` if it was the last tab and the window should close.
    fn close_tab(&mut self, id: u64) -> bool {
        let Some(pos) = self.tabs.iter().position(|t| t.id == id) else {
            return false;
        };
        let removed = self.tabs.remove(pos);
        if let Some(ctrl) = removed.controller {
            unsafe {
                let _ = ctrl.Close();
            }
        }
        if !is_internal_url(&removed.url) {
            self.closed_tabs.push(SessionTab {
                url: removed.url,
                title: removed.title,
                pinned: removed.pinned,
            });
            if self.closed_tabs.len() > MAX_CLOSED_TABS {
                self.closed_tabs.remove(0);
            }
        }

        if self.tabs.is_empty() {
            self.save_session_on_exit();
            return true;
        }

        if self.split_tab_id == Some(id) {
            self.split_tab_id = None;
        }

        if self.active_tab_id == id {
            let next_idx = pos.min(self.tabs.len() - 1);
            let next_id = self.tabs[next_idx].id;
            if self.split_tab_id == Some(next_id) {
                self.split_tab_id = None;
            }
            self.activate_tab(next_id);
        } else {
            self.sync_active_tab_visibility_and_bounds();
            self.push_state();
        }
        false
    }

    fn toggle_split_view(&mut self, secondary_tab_id: Option<u64>) {
        if secondary_tab_id.is_none() && self.split_tab_id.is_some() {
            self.split_tab_id = None;
            self.sync_active_tab_visibility_and_bounds();
            self.push_state();
            return;
        }

        let sec_id = if let Some(req_id) = secondary_tab_id {
            if req_id == self.active_tab_id {
                self.split_tab_id = None;
                self.sync_active_tab_visibility_and_bounds();
                self.push_state();
                return;
            }
            if self.tabs.iter().any(|t| t.id == req_id) {
                req_id
            } else {
                return;
            }
        } else if let Some(existing) = self
            .tabs
            .iter()
            .filter(|t| t.id != self.active_tab_id && !is_internal_url(&t.url))
            .max_by_key(|t| t.last_active_secs)
            .or_else(|| self.tabs.iter().find(|t| t.id != self.active_tab_id))
        {
            existing.id
        } else {
            self.create_tab_entry("https://www.google.com", false, false)
        };

        // Ensure secondary tab has a live web page (if it was rust://newtab, open Google in split pane).
        let mut need_spawn_url: Option<String> = None;
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == sec_id) {
            if is_internal_url(&tab.url) {
                tab.url = "https://www.google.com".to_string();
                tab.title = "Google".to_string();
                if let Ok(mut shared) = tab.shared_url.write() {
                    *shared = tab.url.clone();
                }
            }
            if tab.lazy_unloaded {
                tab.lazy_unloaded = false;
                tab.sleeping = false;
                tab.suspending = false;
                need_spawn_url = Some(tab.url.clone());
            } else if tab.sleeping || tab.suspending {
                if let Some(wv) = tab.webview.as_ref() {
                    if let Ok(wv3) = wv.cast::<ICoreWebView2_3>() {
                        unsafe {
                            let _ = wv3.Resume();
                        }
                    }
                }
                tab.sleeping = false;
                tab.suspending = false;
            } else if tab.controller.is_none() && !tab.creating {
                need_spawn_url = Some(tab.url.clone());
            }
        }

        self.split_tab_id = Some(sec_id);
        if let Some(url) = need_spawn_url {
            self.ensure_tab_webview_and_navigate(sec_id, url);
        }
        self.sync_active_tab_visibility_and_bounds();
        self.push_state();
    }

    fn reopen_closed_tab(&mut self) {
        if let Some(last) = self.closed_tabs.pop() {
            let id = self.create_tab_entry(&last.url, last.pinned, false);
            self.activate_tab(id);
        }
    }

    fn cycle_tab(&mut self, delta: isize) {
        if self.tabs.len() <= 1 {
            return;
        }
        let Some(pos) = self.tabs.iter().position(|t| t.id == self.active_tab_id) else {
            return;
        };
        let len = self.tabs.len() as isize;
        let next = ((pos as isize + delta).rem_euclid(len)) as usize;
        let next_id = self.tabs[next].id;
        self.activate_tab(next_id);
    }

    fn go_back_active(&self) {
        if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if is_internal_url(&tab.url) {
                return;
            }
            if let Some(wv) = tab.webview.as_ref() {
                unsafe {
                    let _ = wv.GoBack();
                }
            }
        }
    }

    fn go_forward_active(&self) {
        if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if is_internal_url(&tab.url) {
                return;
            }
            if let Some(wv) = tab.webview.as_ref() {
                unsafe {
                    let _ = wv.GoForward();
                }
            }
        }
    }

    fn reload_or_stop_active(&mut self) {
        let mut changed = false;
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == self.active_tab_id) {
            if is_internal_url(&tab.url) {
                return;
            }
            if let Some(wv) = tab.webview.as_ref() {
                unsafe {
                    if tab.loading {
                        let _ = wv.Stop();
                        tab.loading = false;
                    } else {
                        let _ = wv.Reload();
                    }
                }
                changed = true;
            }
        }
        if changed {
            self.push_state();
        }
    }

    fn adjust_active_zoom(&mut self, delta: f64) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) else {
            return;
        };
        if is_internal_url(&tab.url) {
            return;
        }
        let next = ((tab.zoom_factor + delta) * 10.0).round() / 10.0;
        self.set_active_zoom(next.clamp(MIN_ZOOM, MAX_ZOOM));
    }

    fn set_active_zoom(&mut self, zoom: f64) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == self.active_tab_id) {
            if is_internal_url(&tab.url) {
                return;
            }
            tab.zoom_factor = zoom;
            if let Some(ctrl) = tab.controller.as_ref() {
                unsafe {
                    let _ = ctrl.SetZoomFactor(zoom);
                }
            }
        }
        self.push_state();
    }

    fn open_active_devtools(&self) {
        if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if is_internal_url(&tab.url) {
                return;
            }
            if let Some(wv) = tab.webview.as_ref() {
                unsafe {
                    let _ = wv.OpenDevToolsWindow();
                }
            }
        }
    }

    fn find_in_active_page(&self, query: &str, backwards: bool) {
        if query.is_empty() {
            self.clear_find_in_active_page();
            return;
        }
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) else {
            return;
        };
        if is_internal_url(&tab.url) {
            return;
        }
        let Some(wv) = tab.webview.as_ref() else {
            return;
        };
        if let Ok(q_json) = serde_json::to_string(query) {
            let js = format!("window.find({q_json}, false, {backwards}, true, false, false, false);");
            let h = HSTRING::from(js);
            unsafe {
                let _ = wv.ExecuteScript(&h, None);
            }
        }
    }

    fn clear_find_in_active_page(&self) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) else {
            return;
        };
        if is_internal_url(&tab.url) {
            return;
        }
        let Some(wv) = tab.webview.as_ref() else {
            return;
        };
        unsafe {
            let _ = wv.ExecuteScript(
                w!("try { window.getSelection().removeAllRanges(); } catch(_) {}"),
                None,
            );
        }
    }

    fn toggle_bookmark_for_active(&mut self, url: Option<String>, title: Option<String>) {
        let (target_url, target_title) = match (url, title) {
            (Some(u), Some(t)) if !u.trim().is_empty() => (u, t),
            _ => {
                let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) else {
                    return;
                };
                if is_internal_url(&tab.url) {
                    self.send_toast("Dahili sayfalar yer imlerine eklenemez", "info");
                    return;
                }
                (tab.url.clone(), tab.title.clone())
            }
        };
        let added = self.store.toggle_bookmark(&target_url, &target_title);
        self.save_store();
        self.send_toast(
            if added {
                "Yer imlerine eklendi"
            } else {
                "Yer imlerinden kaldırıldı"
            },
            "info",
        );
        self.push_state();
    }

    fn sync_adblock_engine(&self) {
        if let Ok(mut eng) = self.adblock.write() {
            *eng = AdblockEngine::new(
                self.store.settings.adblock_enabled,
                &self.store.settings.adblock_whitelist,
                &self.store.settings.adblock_custom_domains,
            );
        }
    }

    fn import_chrome_data(&mut self) {
        if self.incognito {
            self.send_toast("Gizli pencerede Chrome verileri aktarılamaz", "info");
            return;
        }
        let Some(profile_dir) = default_chrome_profile_dir() else {
            self.send_toast("Google Chrome profili bulunamadı", "info");
            return;
        };
        match import_chrome_profile_into_store(&profile_dir, &mut self.store) {
            Ok(summary) => {
                self.save_store();
                self.push_state();
                let total =
                    summary.bookmarks_added + summary.history_added + summary.downloads_added;
                if total == 0 {
                    self.send_toast("Chrome verileri zaten güncel (yeni kayıt yok)", "info");
                } else {
                    self.send_toast(
                        &format!(
                            "Chrome'dan aktarıldı: {} yer imi, {} geçmiş, {} indirme",
                            summary.bookmarks_added,
                            summary.history_added,
                            summary.downloads_added
                        ),
                        "success",
                    );
                }
            }
            Err(err) => {
                self.send_toast(&format!("Chrome aktarımı başarısız: {err}"), "error");
            }
        }
    }

    fn export_bookmarks_html(&mut self) {
        let html = self.store.export_bookmarks_html();
        let target_dir = dirs::download_dir().unwrap_or_else(|| self.data_dir.clone());
        let _ = std::fs::create_dir_all(&target_dir);
        let target_path = target_dir.join("RustBrowser_YerImleri.html");
        match std::fs::write(&target_path, html.as_bytes()) {
            Ok(()) => {
                let bytes = html.len() as u64;
                let seq = DOWNLOAD_SEQ.fetch_add(1, Ordering::Relaxed);
                let item = DownloadItem {
                    id: format!("dl-export-{}-{seq}", Utc::now().timestamp_millis()),
                    filename: "RustBrowser_YerImleri.html".to_string(),
                    url: "rust://bookmarks".to_string(),
                    save_path: target_path.display().to_string(),
                    received_bytes: bytes,
                    total_bytes: bytes,
                    state: "completed".to_string(),
                    started_at: Utc::now().timestamp(),
                };
                if !self.incognito {
                    self.store.upsert_download(item);
                    self.save_store();
                }
                self.push_state();
                self.send_toast(
                    &format!("Yer imleri dışa aktarıldı: {}", target_path.display()),
                    "success",
                );
            }
            Err(err) => {
                self.send_toast(&format!("Yer imleri dışa aktarılamadı: {err}"), "error");
            }
        }
    }

    fn apply_controller_background_theme(&self) {
        let shell_bg = theme_bg_color(self.store.settings.theme, true);
        if let Ok(ctrl2) = self.shell_controller.cast::<ICoreWebView2Controller2>() {
            unsafe {
                let _ = ctrl2.SetDefaultBackgroundColor(shell_bg);
            }
        }
        let tab_bg = theme_bg_color(self.store.settings.theme, false);
        for tab in &self.tabs {
            if let Some(ctrl) = tab.controller.as_ref() {
                if let Ok(ctrl2) = ctrl.cast::<ICoreWebView2Controller2>() {
                    unsafe {
                        let _ = ctrl2.SetDefaultBackgroundColor(tab_bg);
                    }
                }
            }
        }
    }

    fn sample_ram_mb(&self) -> u64 {
        let mut total_bytes: u64 = 0;
        let mut seen_pids: HashSet<u32> = HashSet::new();

        // 1. Current Rust host process
        let self_pid = std::process::id();
        seen_pids.insert(self_pid);
        unsafe {
            let mut pmc = PROCESS_MEMORY_COUNTERS::default();
            let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, cb).as_bool() {
                total_bytes = total_bytes.saturating_add(pmc.WorkingSetSize as u64);
            }
        }

        // 2. All WebView2 child processes via ICoreWebView2Environment8::GetProcessInfos
        let mut wv_pids: Vec<u32> = Vec::new();
        if let Ok(env8) = self.env.cast::<ICoreWebView2Environment8>() {
            if let Ok(collection) = unsafe { env8.GetProcessInfos() } {
                let mut count = 0u32;
                if unsafe { collection.Count(&mut count) }.is_ok() {
                    for i in 0..count {
                        if let Ok(info) = unsafe { collection.GetValueAtIndex(i) } {
                            let mut pid = 0i32;
                            if unsafe { info.ProcessId(&mut pid) }.is_ok() && pid > 0 {
                                wv_pids.push(pid as u32);
                            }
                        }
                    }
                }
            }
        }

        // Fallback to BrowserProcessId if GetProcessInfos returned nothing
        if wv_pids.is_empty() {
            let mut bpid = 0u32;
            if unsafe { self.shell_webview.BrowserProcessId(&mut bpid) }.is_ok() && bpid > 0 {
                wv_pids.push(bpid);
            }
        }

        for pid in wv_pids {
            if !seen_pids.insert(pid) {
                continue;
            }
            unsafe {
                if let Ok(handle) =
                    OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, pid)
                {
                    let mut pmc = PROCESS_MEMORY_COUNTERS::default();
                    let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                    if K32GetProcessMemoryInfo(handle, &mut pmc, cb).as_bool() {
                        total_bytes = total_bytes.saturating_add(pmc.WorkingSetSize as u64);
                    }
                    let _ = CloseHandle(handle);
                }
            }
        }

        total_bytes / (1024 * 1024)
    }

    fn send_ui_action(&self, action: &str) {
        if !self.ui_ready {
            return;
        }
        let payload = serde_json::json!({
            "type": "uiAction",
            "action": action,
        });
        let h = HSTRING::from(payload.to_string());
        unsafe {
            let _ = self.shell_webview.PostWebMessageAsJson(&h);
        }
    }

    fn send_toast(&self, message: &str, level: &str) {
        if !self.ui_ready {
            return;
        }
        let payload = serde_json::json!({
            "type": "uiAction",
            "action": "toast",
            "message": message,
            "level": level,
        });
        let h = HSTRING::from(payload.to_string());
        unsafe {
            let _ = self.shell_webview.PostWebMessageAsJson(&h);
        }
    }

    fn send_adblock_delta(&self, tab_id: u64, tab_blocked: u64, total_blocked: u64) {
        if !self.ui_ready {
            return;
        }
        let payload = serde_json::json!({
            "type": "adblockDelta",
            "tabId": tab_id,
            "tabBlocked": tab_blocked,
            "totalBlocked": total_blocked,
        });
        let h = HSTRING::from(payload.to_string());
        unsafe {
            let _ = self.shell_webview.PostWebMessageAsJson(&h);
        }
    }

    fn send_download_delta(&self, id: &str, received_bytes: u64, total_bytes: u64, state: &str) {
        if !self.ui_ready {
            return;
        }
        let payload = serde_json::json!({
            "type": "downloadDelta",
            "id": id,
            "receivedBytes": received_bytes,
            "totalBytes": total_bytes,
            "state": state,
        });
        let h = HSTRING::from(payload.to_string());
        unsafe {
            let _ = self.shell_webview.PostWebMessageAsJson(&h);
        }
    }

    pub fn push_state(&mut self) {
        if !self.ui_ready {
            return;
        }
        self.state_dirty = false;

        let active_tab = self.tabs.iter().find(|t| t.id == self.active_tab_id);
        let active_url = active_tab.map(|t| t.url.as_str()).unwrap_or("");

        let cws_ext_id = extract_cws_extension_id(active_url);
        let active_site_host = if !is_internal_url(active_url) {
            normalize_host(active_url)
        } else {
            None
        };
        let active_site_whitelisted = active_site_host
            .as_deref()
            .and_then(|h| self.adblock.read().ok().map(|e| e.is_site_whitelisted(h)))
            .unwrap_or(false);
        let active_bookmarked =
            !active_url.is_empty() && self.store.is_bookmarked(active_url);

        let sleeping_count = self.tabs.iter().filter(|t| t.sleeping).count();

        let tabs_snap: Vec<TabUiSnapshot> = self
            .tabs
            .iter()
            .map(|t| TabUiSnapshot {
                id: t.id,
                url: t.url.clone(),
                title: t.title.clone(),
                favicon: t.favicon.clone(),
                pinned: t.pinned,
                muted: t.muted,
                audible: t.audible,
                sleeping: t.sleeping,
                loading: t.loading,
                can_go_back: t.can_go_back,
                can_go_forward: t.can_go_forward,
                blocked_count: t.blocked_count,
                zoom_factor: t.zoom_factor,
                is_internal: is_internal_url(&t.url),
            })
            .collect();

        // Cap history pushed in snapshot to latest 300 entries for instant JSON IPC.
        let history_slice: Vec<HistoryEntry> =
            self.store.history.iter().take(300).cloned().collect();

        let bookmark_folders = self.store.bookmark_folders();

        let payload = StatePayload {
            kind: "state",
            incognito: self.incognito,
            maximized: self.maximized,
            active_tab_id: self.active_tab_id,
            split_tab_id: self.split_tab_id,
            split_ratio: self.split_ratio,
            tabs: tabs_snap,
            settings: &self.store.settings,
            bookmarks: &self.store.bookmarks,
            bookmark_folders,
            history: history_slice,
            downloads: &self.store.downloads,
            extensions: self.loaded_extensions.clone(),
            total_blocked: self.total_blocked,
            ram_mb: self.ram_mb,
            sleeping_count,
            cws_ext_id,
            cws_installing: self.cws_installing.clone(),
            active_site_host,
            active_site_whitelisted,
            active_bookmarked,
        };

        if let Ok(json) = serde_json::to_string(&payload) {
            let h = HSTRING::from(json);
            unsafe {
                let _ = self.shell_webview.PostWebMessageAsJson(&h);
            }
        }
    }
}

fn create_shared_environment(user_data_dir: &Path) -> Result<ICoreWebView2Environment, String> {
    let options_impl = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options_impl.set_are_browser_extensions_enabled(true);
        options_impl.set_enable_tracking_prevention(true);
        options_impl.set_language("tr-TR".to_string());
    }
    let options: ICoreWebView2EnvironmentOptions = options_impl.into();
    let udf = HSTRING::from(user_data_dir.as_os_str());

    let (tx, rx) = std::sync::mpsc::channel();
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |hr, env| {
        let res = match (hr, env) {
            (Ok(()), Some(e)) => Ok(e),
            (Err(e), _) => Err(format!("WebView2 ortamı oluşturulamadı: {e}")),
            (Ok(()), None) => Err("WebView2 ortamı boş döndü".to_string()),
        };
        let _ = tx.send(res);
        Ok(())
    }));

    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &udf, &options, &handler)
            .map_err(|e| format!("CreateCoreWebView2EnvironmentWithOptions başarısız: {e}"))?;
    }

    webview2_com::wait_with_pump(rx)
        .map_err(|e| format!("WebView2 ortam bekleme hatası: {e}"))?
}

fn create_shell_webview(
    env: &ICoreWebView2Environment,
    hwnd: HWND,
    proxy: &EventLoopProxy<UserEvent>,
    shell_nav_armed: Rc<Cell<bool>>,
    theme: ThemeMode,
) -> Result<(ICoreWebView2Controller, ICoreWebView2), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let handler =
        CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |hr, ctrl| {
            let res = match (hr, ctrl) {
                (Ok(()), Some(c)) => Ok(c),
                (Err(e), _) => Err(format!("Chrome kabuğu oluşturulamadı: {e}")),
                (Ok(()), None) => Err("Chrome kabuğu boş döndü".to_string()),
            };
            let _ = tx.send(res);
            Ok(())
        }));

    unsafe {
        env.CreateCoreWebView2Controller(hwnd, &handler)
            .map_err(|e| format!("Shell CreateCoreWebView2Controller hatası: {e}"))?;
    }

    let controller = webview2_com::wait_with_pump(rx)
        .map_err(|e| format!("Shell controller bekleme hatası: {e}"))??;
    let webview = unsafe { controller.CoreWebView2() }
        .map_err(|e| format!("Shell CoreWebView2 hatası: {e}"))?;

    if let Ok(ctrl2) = controller.cast::<ICoreWebView2Controller2>() {
        unsafe {
            let _ = ctrl2.SetDefaultBackgroundColor(theme_bg_color(theme, true));
        }
    }

    if let Ok(settings) = unsafe { webview.Settings() } {
        unsafe {
            let _ = settings.SetAreDefaultContextMenusEnabled(false);
            let _ = settings.SetIsStatusBarEnabled(false);
            let _ = settings.SetIsZoomControlEnabled(false);
            let _ = settings.SetAreDevToolsEnabled(cfg!(debug_assertions));
        }
    }

    // Lock down shell navigation: allow ONLY our one-shot Rust-initiated NavigateToString load
    // (WebView2 reports `data:text/html;charset=utf-8;base64,...` or `about:blank` for NavigateToString).
    let nav_handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            let mut uri_pwstr = PWSTR::null();
            let uri = if unsafe { args.Uri(&mut uri_pwstr) }.is_ok() {
                take_pwstr(uri_pwstr)
            } else {
                String::new()
            };
            let allowed = if shell_nav_armed.get() && is_allowed_shell_uri(&uri) {
                shell_nav_armed.set(false);
                true
            } else {
                false
            };
            if !allowed {
                unsafe {
                    let _ = args.SetCancel(true);
                }
            }
        }
        Ok(())
    }));
    let mut nav_tok = 0i64;
    unsafe {
        let _ = webview.add_NavigationStarting(&nav_handler, &mut nav_tok);
    }

    // IPC bridge from Chrome Shell JS -> Rust (strictly confined to about:blank shell origin).
    let proxy_msg = proxy.clone();
    let msg_handler = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            let mut src_pwstr = PWSTR::null();
            if unsafe { args.Source(&mut src_pwstr) }.is_err() {
                return Ok(());
            }
            let src = take_pwstr(src_pwstr);
            if !is_allowed_shell_uri(&src) {
                return Ok(());
            }
            let mut msg_pwstr = PWSTR::null();
            if unsafe { args.TryGetWebMessageAsString(&mut msg_pwstr) }.is_ok() {
                let raw = take_pwstr(msg_pwstr);
                let _ = proxy_msg.send_event(UserEvent::ChromeMessage(raw));
            }
        }
        Ok(())
    }));
    let mut tok = 0i64;
    unsafe {
        let _ = webview.add_WebMessageReceived(&msg_handler, &mut tok);
    }

    // Keyboard shortcuts inside Chrome Shell
    attach_accelerator_handler(&controller, proxy.clone());

    Ok((controller, webview))
}

fn attach_accelerator_handler(
    controller: &ICoreWebView2Controller,
    proxy: EventLoopProxy<UserEvent>,
) {
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
        if unsafe { args.KeyEventKind(&mut kind) }.is_err() {
            return Ok(());
        }
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
            && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
        {
            return Ok(());
        }
        let mut vk = 0u32;
        if unsafe { args.VirtualKey(&mut vk) }.is_err() {
            return Ok(());
        }

        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let alt = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;

        if let Some(action) = map_shortcut(vk, ctrl, shift, alt) {
            unsafe {
                let _ = args.SetHandled(true);
            }
            let _ = proxy.send_event(UserEvent::Shortcut(action));
        }
        Ok(())
    }));
    let mut tok = 0i64;
    unsafe {
        let _ = controller.add_AcceleratorKeyPressed(&handler, &mut tok);
    }
}

fn map_shortcut(vk: u32, ctrl: bool, shift: bool, alt: bool) -> Option<ShortcutAction> {
    if vk == VK_F5.0 as u32 && !alt {
        return Some(ShortcutAction::Reload);
    }
    if vk == VK_F12.0 as u32 && !ctrl && !alt {
        return Some(ShortcutAction::OpenDevTools);
    }
    if alt && !ctrl && !shift {
        if vk == VK_LEFT.0 as u32 {
            return Some(ShortcutAction::GoBack);
        }
        if vk == VK_RIGHT.0 as u32 {
            return Some(ShortcutAction::GoForward);
        }
    }
    if ctrl && !alt {
        if vk == VK_TAB.0 as u32 {
            return Some(if shift {
                ShortcutAction::PrevTab
            } else {
                ShortcutAction::NextTab
            });
        }
        if !shift {
            match vk {
                0x54 => return Some(ShortcutAction::NewTab),          // T
                0x57 => return Some(ShortcutAction::CloseActiveTab),  // W
                0x4C => return Some(ShortcutAction::FocusOmnibox),    // L
                0x52 => return Some(ShortcutAction::Reload),          // R
                0x44 => return Some(ShortcutAction::BookmarkPage),    // D
                0x48 => return Some(ShortcutAction::OpenHistory),     // H
                0x4A => return Some(ShortcutAction::OpenDownloads),   // J
                0x46 => return Some(ShortcutAction::OpenFind),        // F
                0x30 | 0x60 => return Some(ShortcutAction::ZoomReset), // 0 / Numpad0
                0x6B => return Some(ShortcutAction::ZoomIn),          // Numpad+
                0x6D => return Some(ShortcutAction::ZoomOut),         // Numpad-
                v if v == VK_OEM_PLUS.0 as u32 => return Some(ShortcutAction::ZoomIn),
                v if v == VK_OEM_MINUS.0 as u32 => return Some(ShortcutAction::ZoomOut),
                0x31..=0x39 => return Some(ShortcutAction::SwitchTabIndex((vk - 0x31) as usize)),
                _ => {}
            }
        } else {
            match vk {
                0x54 => return Some(ShortcutAction::ReopenClosedTab),     // Ctrl+Shift+T
                0x42 => return Some(ShortcutAction::ToggleBookmarksBar),  // Ctrl+Shift+B
                0x4E => return Some(ShortcutAction::OpenIncognito),       // Ctrl+Shift+N
                v if v == VK_OEM_PLUS.0 as u32 => return Some(ShortcutAction::ZoomIn), // Ctrl+Shift+=
                _ => {}
            }
        }
    }
    None
}

fn collect_extension_list(
    list: &ICoreWebView2BrowserExtensionList,
) -> Vec<ICoreWebView2BrowserExtension> {
    let mut out = Vec::new();
    let mut count = 0u32;
    if unsafe { list.Count(&mut count) }.is_ok() {
        for i in 0..count {
            if let Ok(ext) = unsafe { list.GetValueAtIndex(i) } {
                out.push(ext);
            }
        }
    }
    out
}

fn download_state_label(state: COREWEBVIEW2_DOWNLOAD_STATE) -> &'static str {
    if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
        "completed"
    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
        "interrupted"
    } else {
        "in_progress"
    }
}

fn default_title_for_url(url: &str) -> String {
    match url.trim().to_ascii_lowercase().as_str() {
        "rust://newtab" => "Yeni Sekme".to_string(),
        "rust://settings" => "Ayarlar".to_string(),
        "rust://history" => "Geçmiş".to_string(),
        "rust://bookmarks" => "Yer İmleri".to_string(),
        "rust://downloads" => "İndirilenler".to_string(),
        "rust://extensions" => "Uzantılar".to_string(),
        _ => Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| url.to_string()),
    }
}

fn parse_resize_direction(dir: &str) -> Option<ResizeDirection> {
    match dir {
        "n" => Some(ResizeDirection::North),
        "s" => Some(ResizeDirection::South),
        "e" => Some(ResizeDirection::East),
        "w" => Some(ResizeDirection::West),
        "ne" => Some(ResizeDirection::NorthEast),
        "nw" => Some(ResizeDirection::NorthWest),
        "se" => Some(ResizeDirection::SouthEast),
        "sw" => Some(ResizeDirection::SouthWest),
        _ => None,
    }
}

fn spawn_incognito_window(initial_url: Option<&str>) {
    if let Ok(exe) = std::env::current_exe() {
        let mut cmd = Command::new(exe);
        cmd.arg("--incognito");
        if let Some(url) = initial_url {
            let trimmed = url.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('-') {
                cmd.arg(trimmed);
            }
        }
        let _ = cmd.spawn();
    }
}

fn is_allowed_shell_uri(uri: &str) -> bool {
    let trimmed = uri.trim();
    let lower = trimmed.to_ascii_lowercase();
    lower == "about:blank" || lower.starts_with("data:text/html")
}

fn find_registered_download_path<'a>(
    downloads: &'a [DownloadItem],
    requested_path: &str,
) -> Option<&'a str> {
    let trimmed = requested_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    downloads
        .iter()
        .find(|d| !d.save_path.is_empty() && d.save_path == trimmed)
        .map(|d| d.save_path.as_str())
}

fn format_explorer_select_arg(path: &str) -> String {
    format!("/select,\"{}\"", path.replace('"', ""))
}

fn open_file_native(hwnd: HWND, path: &str) {
    let file_h = HSTRING::from(path);
    unsafe {
        let _ = ShellExecuteW(
            Some(hwnd),
            w!("open"),
            &file_h,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn pick_folder_dialog(hwnd: HWND) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let mut opts = dialog.GetOptions().ok()?;
        opts |= FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM;
        dialog.SetOptions(opts).ok()?;
        dialog
            .SetTitle(w!("Paketlenmemiş Uzantı Klasörünü Seçin"))
            .ok()?;
        dialog.Show(Some(hwnd)).ok()?;
        let item = dialog.GetResult().ok()?;
        let path_pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = take_pwstr(path_pwstr);
        if path_str.is_empty() {
            None
        } else {
            Some(PathBuf::from(path_str))
        }
    }
}

fn sync_bookmarks_bar_settings(prev: &BrowserSettings, next: &mut BrowserSettings) {
    if next.bookmarks_bar_mode != prev.bookmarks_bar_mode {
        next.show_bookmarks_bar = next.bookmarks_bar_mode != BookmarksBarMode::Hidden;
    } else if next.show_bookmarks_bar != prev.show_bookmarks_bar {
        next.bookmarks_bar_mode = if next.show_bookmarks_bar {
            BookmarksBarMode::Always
        } else {
            BookmarksBarMode::Hidden
        };
    } else {
        next.show_bookmarks_bar = next.bookmarks_bar_mode != BookmarksBarMode::Hidden;
    }
}

fn theme_bg_color(theme: ThemeMode, is_shell: bool) -> COREWEBVIEW2_COLOR {
    match theme {
        ThemeMode::Dark => COREWEBVIEW2_COLOR {
            A: 255,
            R: 7,
            G: 7,
            B: 9,
        },
        ThemeMode::Purple => COREWEBVIEW2_COLOR {
            A: 255,
            R: 11,
            G: 7,
            B: 20,
        },
        ThemeMode::Light => {
            if is_shell {
                COREWEBVIEW2_COLOR {
                    A: 255,
                    R: 230,
                    G: 233,
                    B: 239,
                }
            } else {
                COREWEBVIEW2_COLOR {
                    A: 255,
                    R: 255,
                    G: 255,
                    B: 255,
                }
            }
        }
    }
}

pub fn apply_window_icon(hwnd: HWND) {
    unsafe {
        let Ok(hmodule) = GetModuleHandleW(None) else {
            return;
        };
        let hinst = HINSTANCE::from(hmodule);
        let big_w = GetSystemMetrics(SM_CXICON);
        let big_h = GetSystemMetrics(SM_CYICON);
        let small_w = GetSystemMetrics(SM_CXSMICON);
        let small_h = GetSystemMetrics(SM_CYSMICON);

        // tauri-winres embeds the primary icon at resource ID 32512 (IDI_APPLICATION); fall back to 1.
        for res_id in [32512usize, 1usize] {
            let name = PCWSTR(res_id as *const u16);
            let big = LoadImageW(
                Some(hinst),
                name,
                IMAGE_ICON,
                big_w,
                big_h,
                LR_DEFAULTCOLOR | LR_SHARED,
            );
            let small = LoadImageW(
                Some(hinst),
                name,
                IMAGE_ICON,
                small_w,
                small_h,
                LR_DEFAULTCOLOR | LR_SHARED,
            );
            if let Ok(handle) = big {
                if !handle.is_invalid() {
                    let _ = SendMessageW(
                        hwnd,
                        WM_SETICON,
                        Some(WPARAM(ICON_BIG as usize)),
                        Some(LPARAM(handle.0 as isize)),
                    );
                }
            }
            if let Ok(handle) = small {
                if !handle.is_invalid() {
                    let _ = SendMessageW(
                        hwnd,
                        WM_SETICON,
                        Some(WPARAM(ICON_SMALL as usize)),
                        Some(LPARAM(handle.0 as isize)),
                    );
                }
            }
            if big.is_ok() || small.is_ok() {
                break;
            }
        }
    }
}

pub fn apply_window_theme(hwnd: HWND, theme: ThemeMode) {
    let dark_val: i32 = match theme {
        ThemeMode::Dark | ThemeMode::Purple => 1,
        ThemeMode::Light => 0,
    };
    let corner_pref: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_val as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner_pref as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

unsafe extern "system" fn host_container_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn create_host_containers(parent: HWND, width: i32, height: i32) -> Result<(HWND, HWND), String> {
    let class_name = w!("RustBrowserHostContainer");
    let hinst: HINSTANCE = unsafe {
        GetModuleHandleW(None)
            .map(HINSTANCE::from)
            .unwrap_or_default()
    };

    HOST_CLASS_INIT.call_once(|| unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(host_container_wndproc),
            hInstance: hinst,
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);
    });

    let shell_host = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("RustBrowserShellHost"),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            0,
            0,
            width.max(1),
            height.max(1),
            Some(parent),
            None,
            Some(hinst),
            None,
        )
        .map_err(|e| format!("shell_host_hwnd oluşturulamadı: {e}"))?
    };

    let content_host = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("RustBrowserContentHost"),
            WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            Some(parent),
            None,
            Some(hinst),
            None,
        )
        .map_err(|e| {
            let _ = DestroyWindow(shell_host);
            format!("content_host_hwnd oluşturulamadı: {e}")
        })?
    };

    unsafe {
        let _ = SetWindowPos(
            shell_host,
            Some(HWND_BOTTOM),
            0,
            0,
            width.max(1),
            height.max(1),
            SWP_NOACTIVATE,
        );
        let _ = SetWindowPos(
            content_host,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }

    Ok((shell_host, content_host))
}

fn compute_physical_content_rect_for(
    content_rect: LogicalRect,
    phys_size: (u32, u32),
    scale_factor: f64,
    maximized: bool,
) -> RECT {
    let s = if scale_factor > 0.0 { scale_factor } else { 1.0 };
    let max_w = phys_size.0 as i32;
    let max_h = phys_size.1 as i32;
    let edge_px = if maximized {
        0
    } else {
        (FRAMELESS_RESIZE_EDGE_DIP * s).ceil() as i32
    };

    let raw_left = (content_rect.x * s).round() as i32;
    let raw_top = (content_rect.y * s).round() as i32;
    let raw_right = ((content_rect.x + content_rect.width) * s).round() as i32;
    let raw_bottom = ((content_rect.y + content_rect.height) * s).round() as i32;

    let min_left = edge_px.min(max_w);
    let max_right = (max_w - edge_px).max(min_left);
    let max_bottom = (max_h - edge_px).max(0);

    let left = raw_left.clamp(min_left, max_right);
    let top = raw_top.clamp(0, max_bottom);
    let right = raw_right.clamp(left, max_right);
    let bottom = raw_bottom.clamp(top, max_bottom);

    RECT {
        left,
        top,
        right,
        bottom,
    }
}

fn normalize_path_key(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    canonical.to_string_lossy().to_ascii_lowercase()
}

fn load_extension_path_map(data_dir: &Path) -> HashMap<String, PathBuf> {
    let path = data_dir.join("extensions_map.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<HashMap<String, PathBuf>>(&raw).ok())
        .unwrap_or_default()
}

fn save_extension_path_map(data_dir: &Path, map: &HashMap<String, PathBuf>) {
    let target = data_dir.join("extensions_map.json");
    let tmp = data_dir.join(format!("extensions_map.json.tmp.{}", std::process::id()));
    if let Ok(json) = serde_json::to_string_pretty(map) {
        if std::fs::write(&tmp, json.as_bytes()).is_ok()
            && std::fs::rename(&tmp, &target).is_err()
        {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_core_chrome_shortcuts() {
        assert!(matches!(map_shortcut(0x54, true, false, false), Some(ShortcutAction::NewTab)));
        assert!(matches!(map_shortcut(0x57, true, false, false), Some(ShortcutAction::CloseActiveTab)));
        assert!(matches!(map_shortcut(0x54, true, true, false), Some(ShortcutAction::ReopenClosedTab)));
        assert!(matches!(map_shortcut(0x4C, true, false, false), Some(ShortcutAction::FocusOmnibox)));
        assert!(matches!(map_shortcut(0x46, true, false, false), Some(ShortcutAction::OpenFind)));
        assert!(matches!(map_shortcut(0x4E, true, true, false), Some(ShortcutAction::OpenIncognito)));
        assert!(matches!(map_shortcut(0x31, true, false, false), Some(ShortcutAction::SwitchTabIndex(0))));
        assert!(matches!(map_shortcut(0x39, true, false, false), Some(ShortcutAction::SwitchTabIndex(8))));
        assert!(matches!(map_shortcut(VK_F12.0 as u32, false, false, false), Some(ShortcutAction::OpenDevTools)));
        assert!(matches!(map_shortcut(VK_LEFT.0 as u32, false, false, true), Some(ShortcutAction::GoBack)));
        assert!(matches!(map_shortcut(VK_OEM_PLUS.0 as u32, true, false, false), Some(ShortcutAction::ZoomIn)));
        assert!(matches!(map_shortcut(VK_OEM_PLUS.0 as u32, true, true, false), Some(ShortcutAction::ZoomIn)));
        assert!(map_shortcut(0x43, true, false, false).is_none()); // Ctrl+C not hijacked
    }

    #[test]
    fn shell_uri_and_download_path_security_checks() {
        assert!(is_allowed_shell_uri("about:blank"));
        assert!(is_allowed_shell_uri("ABOUT:BLANK"));
        assert!(is_allowed_shell_uri("data:text/html;charset=utf-8;base64,PGh0bWw+"));
        assert!(!is_allowed_shell_uri("https://evil.example"));
        assert!(!is_allowed_shell_uri("file:///C:/Windows/System32/cmd.exe"));
        assert!(!is_allowed_shell_uri("about:blank#payload"));
        assert!(!is_allowed_shell_uri("data:text/javascript,alert(1)"));
        assert!(!is_allowed_shell_uri(""));

        let downloads = vec![DownloadItem {
            id: "dl-1".to_string(),
            filename: "My Report (Final).pdf".to_string(),
            url: "https://example.com/report.pdf".to_string(),
            save_path: r"C:\Users\Test User\Downloads\My Report (Final).pdf".to_string(),
            received_bytes: 100,
            total_bytes: 100,
            state: "completed".to_string(),
            started_at: 1,
        }];
        assert_eq!(
            find_registered_download_path(
                &downloads,
                r"C:\Users\Test User\Downloads\My Report (Final).pdf"
            ),
            Some(r"C:\Users\Test User\Downloads\My Report (Final).pdf")
        );
        assert_eq!(
            find_registered_download_path(&downloads, r"C:\Windows\System32\calc.exe"),
            None
        );
        assert_eq!(find_registered_download_path(&downloads, ""), None);

        assert_eq!(
            format_explorer_select_arg(r"C:\Users\Test User\Downloads\My Report (Final).pdf"),
            r#"/select,"C:\Users\Test User\Downloads\My Report (Final).pdf""#
        );
        assert_eq!(
            format_explorer_select_arg(r#"C:\Users\Test"User\file.txt"#),
            r#"/select,"C:\Users\TestUser\file.txt""#
        );
    }

    #[test]
    fn resolves_internal_page_titles() {
        assert_eq!(default_title_for_url("rust://newtab"), "Yeni Sekme");
        assert_eq!(default_title_for_url("rust://settings"), "Ayarlar");
        assert_eq!(default_title_for_url("rust://extensions"), "Uzantılar");
        assert_eq!(default_title_for_url("https://github.com/rust-lang"), "github.com");
    }

    #[test]
    fn content_rect_preserves_frameless_resize_edges_when_not_maximized() {
        let logical = LogicalRect {
            x: 0.0,
            y: 82.0,
            width: 1000.0,
            height: 718.0,
        };
        let unmax = compute_physical_content_rect_for(logical, (1500, 1200), 1.5, false);
        assert_eq!(unmax.left, 6);
        assert_eq!(unmax.top, 123);
        assert_eq!(unmax.right, 1494);
        assert_eq!(unmax.bottom, 1194);

        let max = compute_physical_content_rect_for(logical, (1500, 1200), 1.5, true);
        assert_eq!(max.left, 0);
        assert_eq!(max.top, 123);
        assert_eq!(max.right, 1500);
        assert_eq!(max.bottom, 1200);
    }

    #[test]
    fn extension_path_map_round_trips() {
        let dir = std::env::temp_dir().join(format!(
            "kb_app_ext_map_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let mut map = HashMap::new();
        map.insert(
            "cjpalhdlnbpafiamejdnhcphjbkeiagm".to_string(),
            dir.join("Extensions").join("cjpalhdlnbpafiamejdnhcphjbkeiagm"),
        );
        save_extension_path_map(&dir, &map);
        let loaded = load_extension_path_map(&dir);
        assert_eq!(loaded, map);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_background_colors_and_bookmarks_bar_sync() {
        let dark = theme_bg_color(ThemeMode::Dark, true);
        assert_eq!((dark.R, dark.G, dark.B), (7, 7, 9));
        let purple = theme_bg_color(ThemeMode::Purple, false);
        assert_eq!((purple.R, purple.G, purple.B), (11, 7, 20));
        let light_tab = theme_bg_color(ThemeMode::Light, false);
        assert_eq!((light_tab.R, light_tab.G, light_tab.B), (255, 255, 255));

        let prev = BrowserSettings::default();
        let mut next = prev.clone();
        next.bookmarks_bar_mode = BookmarksBarMode::Hidden;
        sync_bookmarks_bar_settings(&prev, &mut next);
        assert!(!next.show_bookmarks_bar);

        let mut next2 = prev.clone();
        next2.show_bookmarks_bar = false;
        sync_bookmarks_bar_settings(&prev, &mut next2);
        assert_eq!(next2.bookmarks_bar_mode, BookmarksBarMode::Hidden);

        let mut next3 = prev.clone();
        next3.bookmarks_bar_mode = BookmarksBarMode::NewTabOnly;
        sync_bookmarks_bar_settings(&prev, &mut next3);
        assert!(next3.show_bookmarks_bar);
    }

    #[test]
    fn deserializes_new_bookmark_and_chrome_import_commands() {
        let c1: ChromeCommand = serde_json::from_str(
            r#"{"type":"addBookmark","url":"https://rust-lang.org","title":"Rust","folder":"Dev"}"#,
        )
        .unwrap();
        assert!(matches!(c1, ChromeCommand::AddBookmark { .. }));

        let c2: ChromeCommand = serde_json::from_str(
            r#"{"type":"updateBookmark","id":"bm-1","title":"Rust","url":"https://rust-lang.org","folder":""}"#,
        )
        .unwrap();
        assert!(matches!(c2, ChromeCommand::UpdateBookmark { .. }));

        let c3: ChromeCommand =
            serde_json::from_str(r#"{"type":"moveBookmark","id":"bm-1","delta":-1}"#).unwrap();
        assert!(matches!(c3, ChromeCommand::MoveBookmark { delta: -1, .. }));

        let c4: ChromeCommand = serde_json::from_str(
            r#"{"type":"renameBookmarkFolder","oldName":"Eski","newName":"Yeni"}"#,
        )
        .unwrap();
        assert!(matches!(c4, ChromeCommand::RenameBookmarkFolder { .. }));

        let c5: ChromeCommand = serde_json::from_str(r#"{"type":"importChromeData"}"#).unwrap();
        assert!(matches!(c5, ChromeCommand::ImportChromeData));

        let c6: ChromeCommand = serde_json::from_str(r#"{"type":"exportBookmarksHtml"}"#).unwrap();
        assert!(matches!(c6, ChromeCommand::ExportBookmarksHtml));

        let c7: ChromeCommand = serde_json::from_str(r#"{"type":"clearBookmarks"}"#).unwrap();
        assert!(matches!(c7, ChromeCommand::ClearBookmarks));

        let c8: ChromeCommand = serde_json::from_str(
            r#"{"type":"openUrlInIncognito","url":"https://example.com"}"#,
        )
        .unwrap();
        assert!(matches!(c8, ChromeCommand::OpenUrlInIncognito { .. }));
    }
}
