use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::omnibox::is_internal_url;
use crate::settings::BrowserSettings;

const MAX_HISTORY_ENTRIES: usize = 2000;
static BOOKMARK_SEQ: AtomicU64 = AtomicU64::new(1);
static SAVE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub id: String,
    pub title: String,
    pub url: String,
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
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.history.iter().take(limit).cloned().collect();
        }

        self.history
            .iter()
            .filter(|entry| {
                entry.title.to_ascii_lowercase().contains(&q)
                    || entry.url.to_ascii_lowercase().contains(&q)
            })
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    pub fn toggle_bookmark(&mut self, url: &str, title: &str) -> bool {
        if let Some(pos) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(pos);
            return false;
        }

        let now_secs = Utc::now().timestamp();
        let now_millis = Utc::now().timestamp_millis();
        let seq = BOOKMARK_SEQ.fetch_add(1, Ordering::Relaxed);
        let display_title = if title.trim().is_empty() {
            url.to_string()
        } else {
            title.to_string()
        };

        self.bookmarks.push(Bookmark {
            id: format!("bm-{now_millis}-{seq}"),
            title: display_title,
            url: url.to_string(),
            created_at: now_secs,
        });
        true
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|b| b.url == url)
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
