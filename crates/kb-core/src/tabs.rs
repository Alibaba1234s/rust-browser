use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabMeta {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub audible: bool,
    pub sleeping: bool,
    pub last_active_secs: u64,
}

pub fn select_tabs_to_sleep(
    tabs: &[TabMeta],
    active_id: u64,
    now_secs: u64,
    timeout_secs: u64,
) -> Vec<u64> {
    if timeout_secs == 0 {
        return Vec::new();
    }

    tabs.iter()
        .filter(|tab| {
            if tab.id == active_id || tab.pinned || tab.audible || tab.sleeping {
                return false;
            }
            let lower = tab.url.trim().to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://")) {
                return false;
            }
            now_secs.saturating_sub(tab.last_active_secs) >= timeout_secs
        })
        .map(|tab| tab.id)
        .collect()
}
