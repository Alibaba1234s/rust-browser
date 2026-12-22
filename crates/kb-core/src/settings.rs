use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SearchEngine {
    #[default]
    Google,
    DuckDuckGo,
    Bing,
    Yandex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TabLayout {
    #[default]
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BrowserSettings {
    pub adblock_enabled: bool,
    pub adblock_whitelist: Vec<String>,
    pub adblock_custom_domains: Vec<String>,
    pub sleep_timeout_secs: u64,
    pub search_engine: SearchEngine,
    pub theme: ThemeMode,
    pub tab_layout: TabLayout,
    pub show_bookmarks_bar: bool,
    pub restore_session: bool,
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            adblock_enabled: true,
            adblock_whitelist: Vec::new(),
            adblock_custom_domains: Vec::new(),
            sleep_timeout_secs: 300,
            search_engine: SearchEngine::default(),
            theme: ThemeMode::default(),
            tab_layout: TabLayout::default(),
            show_bookmarks_bar: true,
            restore_session: true,
        }
    }
}
