use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::omnibox::is_internal_url;
use crate::settings::BrowserSettings;

pub const MAX_HISTORY_ENTRIES: usize = 2000;
static BOOKMARK_SEQ: AtomicU64 = AtomicU64::new(1);
static SAVE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub folder: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visited_at: i64,
    pub visit_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadItem {
    pub id: String,
    pub filename: String,
    pub url: String,
    pub save_path: String,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub state: String,
    pub started_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BrowserStore {
    pub settings: BrowserSettings,
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
    pub downloads: Vec<DownloadItem>,
    pub session_tabs: Vec<SessionTab>,
    #[serde(skip)]
    data_dir: PathBuf,
}

impl Default for BrowserStore {
    fn default() -> Self {
        Self {
            settings: BrowserSettings::default(),
            bookmarks: Vec::new(),
            history: Vec::new(),
            downloads: Vec::new(),
            session_tabs: Vec::new(),
            data_dir: Self::default_data_dir(),
        }
    }
}

impl BrowserStore {
    pub fn default_data_dir() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("RustBrowser")
    }

    pub fn load_or_default(dir: &Path) -> Self {
        let state_path = dir.join("state.json");
        let mut store = match fs::read_to_string(&state_path) {
            Ok(contents) => serde_json::from_str::<Self>(&contents).unwrap_or_default(),
            Err(_) => Self::default(),
        };
        store.data_dir = dir.to_path_buf();
        store
    }

    pub fn save(&self) -> Result<(), String> {
        fs::create_dir_all(&self.data_dir)
            .map_err(|e| format!("failed to create data dir: {e}"))?;

        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("failed to serialize store: {e}"))?;

        let target_path = self.data_dir.join("state.json");
        let seq = SAVE_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!("state.json.tmp.{}.{seq}", std::process::id());
        let tmp_path = self.data_dir.join(tmp_name);

        if let Err(e) = fs::write(&tmp_path, json.as_bytes()) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("failed to write temp state file: {e}"));
        }

        if let Err(e) = fs::rename(&tmp_path, &target_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("failed to atomically replace state file: {e}"));
        }

        Ok(())
    }

    pub fn record_visit(&mut self, url: &str, title: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty()
            || is_internal_url(trimmed)
            || trimmed.to_ascii_lowercase().starts_with("about:")
        {
            return;
        }

        let now = Utc::now().timestamp();
        if let Some(pos) = self.history.iter().position(|e| e.url == trimmed) {
            let mut existing = self.history.remove(pos);
            existing.visited_at = now;
            existing.visit_count = existing.visit_count.saturating_add(1);
            if !title.trim().is_empty() {
                existing.title = title.to_string();
            }
            self.history.insert(0, existing);
        } else {
            self.history.insert(
                0,
                HistoryEntry {
                    url: trimmed.to_string(),
                    title: title.to_string(),
                    visited_at: now,
                    visit_count: 1,
                },
            );
        }

        self.history.truncate(MAX_HISTORY_ENTRIES);
    }

    pub fn search_history(&self, query: &str, limit: usize) -> Vec<HistoryEntry> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.history.iter().take(limit).cloned().collect();
        }

        self.history
            .iter()
            .filter(|entry| {
                entry.title.to_lowercase().contains(&q) || entry.url.to_lowercase().contains(&q)
            })
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    pub fn add_bookmark(&mut self, url: &str, title: &str, folder: &str) -> Bookmark {
        let trimmed_url = url.trim();
        let trimmed_folder = folder.trim();
        let now = Utc::now();
        let now_secs = now.timestamp();
        let now_millis = now.timestamp_millis();
        let seq = BOOKMARK_SEQ.fetch_add(1, Ordering::Relaxed);
        let display_title = if title.trim().is_empty() {
            trimmed_url.to_string()
        } else {
            title.trim().to_string()
        };

        let bm = Bookmark {
            id: format!("bm-{now_millis}-{seq}"),
            title: display_title,
            url: trimmed_url.to_string(),
            folder: trimmed_folder.to_string(),
            created_at: now_secs,
        };
        self.bookmarks.push(bm.clone());
        bm
    }

    pub fn toggle_bookmark(&mut self, url: &str, title: &str) -> bool {
        let trimmed = url.trim();
        if let Some(pos) = self.bookmarks.iter().position(|b| b.url == trimmed) {
            self.bookmarks.remove(pos);
            return false;
        }
        let _ = self.add_bookmark(trimmed, title, "");
        true
    }

    pub fn update_bookmark(&mut self, id: &str, title: &str, url: &str, folder: &str) -> bool {
        let Some(bm) = self.bookmarks.iter_mut().find(|b| b.id == id) else {
            return false;
        };
        let clean_url = url.trim();
        if !clean_url.is_empty() {
            bm.url = clean_url.to_string();
        }
        let clean_title = title.trim();
        bm.title = if clean_title.is_empty() {
            bm.url.clone()
        } else {
            clean_title.to_string()
        };
        bm.folder = folder.trim().to_string();
        true
    }

    pub fn delete_bookmark(&mut self, id: &str) -> bool {
        let before = self.bookmarks.len();
        self.bookmarks.retain(|b| b.id != id);
        self.bookmarks.len() != before
    }

    pub fn move_bookmark(&mut self, id: &str, delta: i32) -> bool {
        if delta == 0 {
            return false;
        }
        let Some(pos) = self.bookmarks.iter().position(|b| b.id == id) else {
            return false;
        };
        let folder = self.bookmarks[pos].folder.clone();
        // Move relative to siblings in the same folder so visual order shifts cleanly
        let sibling_indices: Vec<usize> = self
            .bookmarks
            .iter()
            .enumerate()
            .filter(|(_, b)| b.folder == folder)
            .map(|(i, _)| i)
            .collect();
        let Some(sib_pos) = sibling_indices.iter().position(|&i| i == pos) else {
            return false;
        };
        let target_sib_pos = if delta < 0 {
            sib_pos.saturating_sub((-delta) as usize)
        } else {
            (sib_pos + delta as usize).min(sibling_indices.len().saturating_sub(1))
        };
        if target_sib_pos == sib_pos {
            return false;
        }
        let target_idx = sibling_indices[target_sib_pos];
        self.bookmarks.swap(pos, target_idx);
        true
    }

    pub fn rename_bookmark_folder(&mut self, old_name: &str, new_name: &str) -> usize {
        let old_t = old_name.trim();
        let new_t = new_name.trim();
        if old_t.is_empty() || old_t == new_t {
            return 0;
        }
        let mut count = 0usize;
        for bm in &mut self.bookmarks {
            if bm.folder == old_t {
                bm.folder = new_t.to_string();
                count += 1;
            } else if let Some(rest) = bm.folder.strip_prefix(&format!("{old_t} / ")) {
                bm.folder = if new_t.is_empty() {
                    rest.to_string()
                } else {
                    format!("{new_t} / {rest}")
                };
                count += 1;
            }
        }
        count
    }

    pub fn bookmark_folders(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for bm in &self.bookmarks {
            if !bm.folder.trim().is_empty() {
                set.insert(bm.folder.trim().to_string());
            }
        }
        set.into_iter().collect()
    }

    pub fn clear_bookmarks(&mut self) {
        self.bookmarks.clear();
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        let trimmed = url.trim();
        self.bookmarks.iter().any(|b| b.url == trimmed)
    }

    pub fn export_bookmarks_html(&self) -> String {
        fn esc(s: &str) -> String {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        }
        let mut out = String::from(
            "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
             <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
             <TITLE>Rust Browser Yer İmleri</TITLE>\n\
             <H1>Rust Browser Yer İmleri</H1>\n<DL><p>\n",
        );
        // Root (Yer İmleri Çubuğu)
        out.push_str("  <DT><H3 PERSONAL_TOOLBAR_FOLDER=\"true\">Yer İmleri Çubuğu</H3>\n  <DL><p>\n");
        for bm in self.bookmarks.iter().filter(|b| b.folder.is_empty()) {
            out.push_str(&format!(
                "    <DT><A HREF=\"{}\" ADD_DATE=\"{}\">{}</A>\n",
                esc(&bm.url),
                bm.created_at,
                esc(&bm.title)
            ));
        }
        for folder in self.bookmark_folders() {
            out.push_str(&format!("    <DT><H3>{}</H3>\n    <DL><p>\n", esc(&folder)));
            for bm in self.bookmarks.iter().filter(|b| b.folder == folder) {
                out.push_str(&format!(
                    "      <DT><A HREF=\"{}\" ADD_DATE=\"{}\">{}</A>\n",
                    esc(&bm.url),
                    bm.created_at,
                    esc(&bm.title)
                ));
            }
            out.push_str("    </DL><p>\n");
        }
        out.push_str("  </DL><p>\n</DL><p>\n");
        out
    }

    pub fn upsert_download(&mut self, item: DownloadItem) {
        if let Some(existing) = self.downloads.iter_mut().find(|d| d.id == item.id) {
            *existing = item;
        } else {
            self.downloads.insert(0, item);
        }
    }

    pub fn clear_downloads(&mut self) {
        self.downloads.clear();
    }
}
