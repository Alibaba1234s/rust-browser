use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::store::{Bookmark, BrowserStore, DownloadItem, HistoryEntry, MAX_HISTORY_ENTRIES};

const CHROME_EPOCH_OFFSET_SECS: i64 = 11_644_473_600;
static IMPORT_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeImportSummary {
    pub profile_found: bool,
    pub bookmarks_added: usize,
    pub history_added: usize,
    pub downloads_added: usize,
}

pub fn default_chrome_profile_dir() -> Option<PathBuf> {
    let base = dirs::data_local_dir()?
        .join("Google")
        .join("Chrome")
        .join("User Data");
    let def = base.join("Default");
    if def.is_dir() {
        return Some(def);
    }
    if base.is_dir() {
        return Some(base);
    }
    None
}

pub fn chrome_webkit_us_to_unix_secs(webkit_us: i64) -> i64 {
    if webkit_us <= 0 {
        return Utc::now().timestamp();
    }
    let secs = (webkit_us / 1_000_000) - CHROME_EPOCH_OFFSET_SECS;
    if secs > 0 {
        secs
    } else {
        Utc::now().timestamp()
    }
}

pub fn parse_chrome_bookmarks_json(raw: &str) -> Result<Vec<Bookmark>, String> {
    let root: Value =
        serde_json::from_str(raw).map_err(|e| format!("Chrome yer imleri JSON hatası: {e}"))?;
    let Some(roots) = root.get("roots").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    let mut seen_urls = HashSet::new();

    if let Some(bar) = roots.get("bookmark_bar") {
        collect_chrome_nodes(bar, "", &mut out, &mut seen_urls);
    }
    if let Some(other) = roots.get("other") {
        collect_chrome_nodes(other, "Diğer Yer İmleri", &mut out, &mut seen_urls);
    }
    if let Some(synced) = roots.get("synced") {
        collect_chrome_nodes(synced, "Mobil Yer İmleri", &mut out, &mut seen_urls);
    }

    Ok(out)
}

fn collect_chrome_nodes(
    node: &Value,
    folder_path: &str,
    out: &mut Vec<Bookmark>,
    seen_urls: &mut HashSet<String>,
) {
    let node_type = node.get("type").and_then(Value::as_str).unwrap_or("");
    if node_type == "url" {
        let url = node
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if url.is_empty() || !seen_urls.insert(url.clone()) {
            return;
        }
        let title = node
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let added_us = node
            .get("date_added")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let seq = IMPORT_SEQ.fetch_add(1, Ordering::Relaxed);
        out.push(Bookmark {
            id: format!("bm-chrome-{seq}"),
            title: if title.is_empty() { url.clone() } else { title },
            url,
            folder: folder_path.to_string(),
            created_at: chrome_webkit_us_to_unix_secs(added_us),
        });
        return;
    }

    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            let ctype = child.get("type").and_then(Value::as_str).unwrap_or("");
            if ctype == "folder" {
                let cname = child
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let next_folder = if folder_path.is_empty() {
                    cname.to_string()
                } else if cname.is_empty() {
                    folder_path.to_string()
                } else {
                    format!("{folder_path} / {cname}")
                };
                collect_chrome_nodes(child, &next_folder, out, seen_urls);
            } else {
                collect_chrome_nodes(child, folder_path, out, seen_urls);
            }
        }
    }
}

pub fn import_chrome_profile_into_store(
    profile_dir: &Path,
    store: &mut BrowserStore,
) -> Result<ChromeImportSummary, String> {
    if !profile_dir.is_dir() {
        return Ok(ChromeImportSummary::default());
    }
    let mut summary = ChromeImportSummary {
        profile_found: true,
        ..Default::default()
    };

    // 1. Bookmarks JSON
    let bm_path = profile_dir.join("Bookmarks");
    if bm_path.is_file() {
        if let Ok(raw) = fs::read_to_string(&bm_path) {
            if let Ok(parsed) = parse_chrome_bookmarks_json(&raw) {
                let mut existing: HashSet<String> =
                    store.bookmarks.iter().map(|b| b.url.clone()).collect();
                for bm in parsed {
                    if existing.insert(bm.url.clone()) {
                        store.bookmarks.push(bm);
                        summary.bookmarks_added += 1;
                    }
                }
            }
        }
    }

    // 2. History & Downloads SQLite (copied to temp file so open Chrome locks don't fail)
    let hist_path = profile_dir.join("History");
    if hist_path.is_file() {
        let (hist_rows, dl_rows) = read_chrome_history_sqlite(&hist_path)?;

        let mut existing_hist: HashSet<String> =
            store.history.iter().map(|h| h.url.clone()).collect();
        for entry in hist_rows {
            if existing_hist.insert(entry.url.clone()) {
                store.history.push(entry);
                summary.history_added += 1;
            }
        }
        store
            .history
            .sort_by_key(|a| std::cmp::Reverse(a.visited_at));
        store.history.truncate(MAX_HISTORY_ENTRIES);

        let mut existing_dl: HashSet<String> = store
            .downloads
            .iter()
            .map(|d| format!("{}|{}", d.save_path, d.url))
            .collect();
        for dl in dl_rows {
            let key = format!("{}|{}", dl.save_path, dl.url);
            if existing_dl.insert(key) {
                store.downloads.push(dl);
                summary.downloads_added += 1;
            }
        }
        store
            .downloads
            .sort_by_key(|a| std::cmp::Reverse(a.started_at));
        store.downloads.truncate(200);
    }

    Ok(summary)
}

#[cfg(windows)]
fn read_chrome_history_sqlite(
    history_db_path: &Path,
) -> Result<(Vec<HistoryEntry>, Vec<DownloadItem>), String> {
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use windows::Win32::Foundation::FreeLibrary;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_core::{s, w};

    type Sqlite3 = c_void;
    type Sqlite3Stmt = c_void;
    type OpenV2Fn = unsafe extern "C" fn(*const c_char, *mut *mut Sqlite3, c_int, *const c_char) -> c_int;
    type CloseV2Fn = unsafe extern "C" fn(*mut Sqlite3) -> c_int;
    type PrepareV2Fn = unsafe extern "C" fn(
        *mut Sqlite3,
        *const c_char,
        c_int,
        *mut *mut Sqlite3Stmt,
        *mut *const c_char,
    ) -> c_int;
    type StepFn = unsafe extern "C" fn(*mut Sqlite3Stmt) -> c_int;
    type FinalizeFn = unsafe extern "C" fn(*mut Sqlite3Stmt) -> c_int;
    type ColTextFn = unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> *const u8;
    type ColInt64Fn = unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> i64;

    const SQLITE_OK: c_int = 0;
    const SQLITE_ROW: c_int = 100;
    const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;

    // Copy History DB to a unique temp file to bypass Chrome file lock
    let seq = IMPORT_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_db = std::env::temp_dir().join(format!(
        "rust_browser_chrome_hist_{}_{seq}.db",
        std::process::id()
    ));
    fs::copy(history_db_path, &tmp_db)
        .map_err(|e| format!("Chrome History kopyalanamadı: {e}"))?;

    struct TempCleanup(PathBuf);
    impl Drop for TempCleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let _cleanup = TempCleanup(tmp_db.clone());

    let lib = unsafe { LoadLibraryW(w!("winsqlite3.dll")) }
        .map_err(|e| format!("winsqlite3.dll yüklenemedi: {e}"))?;

    struct LibGuard(windows::Win32::Foundation::HMODULE);
    impl Drop for LibGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = FreeLibrary(self.0);
            }
        }
    }
    let _lib_guard = LibGuard(lib);

    unsafe {
        let open_v2: OpenV2Fn = std::mem::transmute(
            GetProcAddress(lib, s!("sqlite3_open_v2"))
                .ok_or_else(|| "sqlite3_open_v2 bulunamadı".to_string())?,
        );
        let close_v2: CloseV2Fn = std::mem::transmute(
            GetProcAddress(lib, s!("sqlite3_close_v2"))
                .ok_or_else(|| "sqlite3_close_v2 bulunamadı".to_string())?,
        );
        let prepare_v2: PrepareV2Fn = std::mem::transmute(
            GetProcAddress(lib, s!("sqlite3_prepare_v2"))
                .ok_or_else(|| "sqlite3_prepare_v2 bulunamadı".to_string())?,
        );
        let step: StepFn = std::mem::transmute(
            GetProcAddress(lib, s!("sqlite3_step"))
                .ok_or_else(|| "sqlite3_step bulunamadı".to_string())?,
        );
        let finalize: FinalizeFn = std::mem::transmute(
            GetProcAddress(lib, s!("sqlite3_finalize"))
                .ok_or_else(|| "sqlite3_finalize bulunamadı".to_string())?,
        );
        let col_text: ColTextFn = std::mem::transmute(
            GetProcAddress(lib, s!("sqlite3_column_text"))
                .ok_or_else(|| "sqlite3_column_text bulunamadı".to_string())?,
        );
        let col_int64: ColInt64Fn = std::mem::transmute(
            GetProcAddress(lib, s!("sqlite3_column_int64"))
                .ok_or_else(|| "sqlite3_column_int64 bulunamadı".to_string())?,
        );

        let path_c = CString::new(tmp_db.to_string_lossy().as_bytes())
            .map_err(|_| "Geçersiz geçici DB yolu".to_string())?;
        let mut db: *mut Sqlite3 = std::ptr::null_mut();
        if open_v2(path_c.as_ptr(), &mut db, SQLITE_OPEN_READONLY, std::ptr::null()) != SQLITE_OK
            || db.is_null()
        {
            if !db.is_null() {
                close_v2(db);
            }
            return Err("Chrome History veritabanı açılamadı".to_string());
        }

        let read_str = |stmt: *mut Sqlite3Stmt, idx: c_int| -> String {
            let ptr = col_text(stmt, idx);
            if ptr.is_null() {
                String::new()
            } else {
                CStr::from_ptr(ptr as *const c_char)
                    .to_string_lossy()
                    .into_owned()
            }
        };

        // 1. Read recent URLs
        let mut history = Vec::new();
        let sql_hist = CString::new(
            "SELECT url, title, visit_count, last_visit_time FROM urls \
             WHERE url LIKE 'http://%' OR url LIKE 'https://%' \
             ORDER BY last_visit_time DESC LIMIT 2000",
        )
        .unwrap();
        let mut stmt: *mut Sqlite3Stmt = std::ptr::null_mut();
        if prepare_v2(db, sql_hist.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) == SQLITE_OK
            && !stmt.is_null()
        {
            while step(stmt) == SQLITE_ROW {
                let url = read_str(stmt, 0);
                if url.is_empty() {
                    continue;
                }
                let title = read_str(stmt, 1);
                let count = col_int64(stmt, 2).max(1) as u32;
                let last_us = col_int64(stmt, 3);
                history.push(HistoryEntry {
                    title: if title.trim().is_empty() {
                        url.clone()
                    } else {
                        title
                    },
                    url,
                    visited_at: chrome_webkit_us_to_unix_secs(last_us),
                    visit_count: count,
                });
            }
            finalize(stmt);
        }

        // 2. Read recent Downloads
        let mut downloads = Vec::new();
        let sql_dl = CString::new(
            "SELECT d.id, d.target_path, COALESCE(u.url, d.tab_url, ''), \
             d.received_bytes, d.total_bytes, d.state, d.start_time \
             FROM downloads d \
             LEFT JOIN downloads_url_chains u ON u.id = d.id AND u.chain_index = 0 \
             ORDER BY d.start_time DESC LIMIT 150",
        )
        .unwrap();
        let mut stmt_dl: *mut Sqlite3Stmt = std::ptr::null_mut();
        if prepare_v2(db, sql_dl.as_ptr(), -1, &mut stmt_dl, std::ptr::null_mut()) == SQLITE_OK
            && !stmt_dl.is_null()
        {
            while step(stmt_dl) == SQLITE_ROW {
                let id_num = col_int64(stmt_dl, 0);
                let target_path = read_str(stmt_dl, 1);
                let url = read_str(stmt_dl, 2);
                let received = col_int64(stmt_dl, 3).max(0) as u64;
                let total = col_int64(stmt_dl, 4).max(0) as u64;
                let state_num = col_int64(stmt_dl, 5);
                let start_us = col_int64(stmt_dl, 6);

                let filename = Path::new(&target_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("dosya")
                    .to_string();
                let state = match state_num {
                    1 => "completed",
                    2 | 3 => "interrupted",
                    _ => "in_progress",
                }
                .to_string();
                downloads.push(DownloadItem {
                    id: format!("dl-chrome-{id_num}"),
                    filename,
                    url,
                    save_path: target_path,
                    received_bytes: received,
                    total_bytes: total.max(received),
                    state,
                    started_at: chrome_webkit_us_to_unix_secs(start_us),
                });
            }
            finalize(stmt_dl);
        }

        close_v2(db);
        Ok((history, downloads))
    }
}

#[cfg(not(windows))]
fn read_chrome_history_sqlite(
    _history_db_path: &Path,
) -> Result<(Vec<HistoryEntry>, Vec<DownloadItem>), String> {
    Ok((Vec::new(), Vec::new()))
}
