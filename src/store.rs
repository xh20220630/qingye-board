//! Local persistence for GXboard features.
//!
//! State is replaced atomically. Sensitive fields are bound to the Windows user.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::Software;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AiProfile {
    pub id: String,
    pub name: String,
    pub base: String,
    pub model: String,
    #[serde(with = "crate::secrets")]
    pub key: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub ai_profiles: Vec<AiProfile>,
    pub ai_active: String,
    pub ai_acp: String,
    pub theme: String,
    pub accent: String,
    pub layout: String,
    pub reduced_motion: bool,
    pub collapsed: bool,
    pub display_name: String,
    pub close_to_tray: bool,
    pub minimize_to_tray: bool,
    pub tray_enabled: bool,
    pub launch_at_startup: bool,
    pub show_table_comments: bool,
    pub show_field_types: bool,
    pub ai_provider: String,
    pub ai_configured: bool,
    pub ai_base_url: String,
    pub ai_model: String,
    #[serde(with = "crate::secrets")]
    pub ai_api_key: String,
    pub ai_auto_redis: bool,
    pub ai_confirm_delete: bool,
    pub ai_confirm_update: bool,
    pub ai_confirm_insert: bool,
    pub ai_confirm_query: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "light".to_string(),
            accent: "ink".to_string(),
            layout: "side".to_string(),
            reduced_motion: false,
            collapsed: false,
            display_name: String::new(),
            close_to_tray: true,
            minimize_to_tray: true,
            tray_enabled: true,
            launch_at_startup: false,
            show_table_comments: true,
            show_field_types: true,
            ai_profiles: vec![],
            ai_active: String::new(),
            ai_acp: String::new(),
            ai_provider: "deepseek".to_string(),
            ai_configured: false,
            ai_base_url: "https://api.deepseek.com".to_string(),
            ai_model: "deepseek-flash".to_string(),
            ai_api_key: String::new(),
            ai_auto_redis: false,
            ai_confirm_delete: true,
            ai_confirm_update: true,
            ai_confirm_insert: true,
            ai_confirm_query: false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DbTransport {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub jump: String,
    pub mode: ConnectionMode,
    pub host: String,
    pub port: String,
    pub user: String,
    #[serde(with = "crate::secrets")]
    pub password: String,
    pub ca: String,
    pub identity: String,
    pub certificate: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionMode {
    #[default]
    Direct,
    Tls,
    Ssh,
    Http,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DbProfile {
    pub transport: DbTransport,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: String,
    pub username: String,
    #[serde(with = "crate::secrets")]
    pub password: String,
    pub database: String,
    /// SQLite file path.
    pub path: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WebDav {
    pub folder: String,
    pub username: String,
    #[serde(with = "crate::secrets")]
    pub password: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quiet_xml: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Monitor {
    pub timeout_sec: u32,
    pub retries: u32,
    pub notify: bool,
    pub id: String,
    pub name: String,
    pub url: String,
    pub keyword: String,
    pub interval_sec: u32,
    pub enabled: bool,
    pub last_ok: Option<bool>,
    pub last_status: Option<u16>,
    pub last_latency_ms: Option<u64>,
    pub last_message: String,
    pub last_checked: String,
    pub fail_streak: u32,
    pub samples: Vec<MonitorSample>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MonitorSample {
    pub time: String,
    pub ok: bool,
    pub status: Option<u16>,
    pub latency_ms: u64,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ServiceLogin {
    pub username: String,
    #[serde(with = "crate::secrets")]
    pub password: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SshProfile {
    pub kind: String,
    pub options: std::collections::BTreeMap<String, String>,
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: String,
    pub username: String,
    pub identity_file: String,
    #[serde(with = "crate::secrets")]
    pub password: String,
    pub note: String,
}

impl SshProfile {
    pub const LOCAL_CONFIG: &str = "ssh-config";

    pub fn is_local_config(&self) -> bool {
        self.kind == Self::LOCAL_CONFIG
    }

    pub fn address(&self) -> String {
        if self.is_local_config() || self.kind == "serial" {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApiStep {
    #[serde(with = "crate::secrets")]
    pub pre_script: String,
    #[serde(with = "crate::secrets")]
    pub post_script: String,
    pub scripts_disabled: bool,
    pub timeout_secs: u64,
    pub id: String,
    #[serde(with = "crate::secrets")]
    pub name: String,
    pub method: String,
    #[serde(with = "crate::secrets")]
    pub url: String,
    #[serde(with = "crate::secrets")]
    pub headers: String,
    #[serde(with = "crate::secrets")]
    pub body: String,
    pub expect_status: String,
    #[serde(with = "crate::secrets")]
    pub expect_body: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ApiSuite {
    pub id: String,
    pub name: String,
    pub steps: Vec<ApiStep>,
    pub last_ok: Option<bool>,
    #[serde(with = "crate::secrets")]
    pub last_log: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteProfile {
    pub id: String,
    pub name: String,
    pub domain: String,
    pub local_dir: String,
    pub remote_dir: String,
    pub port: String,
    pub ssh_id: String,
    pub last_ok: Option<bool>,
    pub last_deploy: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TunnelProfile {
    pub name: String,
    pub url: String,
    #[serde(with = "crate::secrets")]
    pub token: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessage {
    #[serde(default, with = "crate::secrets")]
    pub trace: String,
    #[serde(default)]
    pub endpoint: String,
    pub from_user: bool,
    #[serde(with = "crate::secrets")]
    pub content: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub endpoint: String,
    pub name: String,
    #[serde(with = "crate::secrets")]
    pub token: String,
    pub revision: i64,
    pub expires: i64,
    pub payments: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistentState {
    #[serde(default, with = "crate::secrets")]
    pub last_image: String,
    pub assistant: crate::app::assistant::Preferences,
    pub account: Account,
    pub recent_items: Vec<(String, i64)>,
    pub pinned_connections: std::collections::HashSet<String>,
    pub quick_tools: Vec<String>,
    pub home_selected: Option<String>,
    pub messages: Vec<ChatMessage>,
    pub conversations: Vec<Vec<ChatMessage>>,
    pub monitor_channel: Option<ServiceLogin>,
    pub monitor_feishu: bool,
    pub recent_connections: Vec<String>,
    pub webdav: WebDav,
    pub tunnels: Vec<TunnelProfile>,
    pub logins: std::collections::HashMap<String, ServiceLogin>,
    #[serde(skip)]
    pub load_error: Option<String>,
    pub install_root: String,
    pub favorite_tools: std::collections::HashSet<String>,
    pub settings: Settings,
    pub databases: Vec<DbProfile>,
    pub notes: Vec<Note>,
    pub monitors: Vec<Monitor>,
    pub ssh_profiles: Vec<SshProfile>,
    pub api_suites: Vec<ApiSuite>,
    pub sites: Vec<SiteProfile>,
    /// Last known catalog (installed flags, running state, selected versions).
    /// `None` means "use the bundled initial catalog".
    pub software: Option<Vec<Software>>,
}

impl PersistentState {
    pub fn store_dir() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        // 旧版本迁移、草稿、证书和软件目录都从同一根路径派生。
        // 开发版不读取正式配置，也不通过修改 LOCALAPPDATA 影响外部进程。
        base.join(if crate::DEVELOPMENT {
            "GXboard-dev"
        } else {
            "GXboard"
        })
    }

    pub fn store_path() -> PathBuf {
        Self::store_dir().join("state-v8.json")
    }

    fn fresh() -> Self {
        Self {
            // 首次启动沿用 Settings 的黑白强调色，历史用户仍可保留选择的色板。
            settings: Settings {
                theme: "dark".into(),
                layout: "top".into(),
                display_name: "青也".into(),
                ..Settings::default()
            },
            ..Self::default()
        }
    }

    pub fn load() -> Self {
        let mut path = Self::store_path();
        for fallback in [
            "state-v7.json",
            "state-v6.json",
            "state-v5.json",
            "state-v4.json",
            "state.json",
        ] {
            if matches!(path.try_exists(), Ok(false)) {
                path = Self::store_dir().join(fallback);
            }
        }
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Self>(&text) {
                Ok(mut state) => {
                    if path != Self::store_path()
                        && !path.ends_with("state-v7.json")
                        && !path.ends_with("state-v6.json")
                    {
                        if state.settings.accent == "indigo" {
                            state.settings.accent = "ink".into();
                        } else if !path.ends_with("state-v5.json")
                            && state.settings.layout == "top"
                            && state.settings.accent == "ink"
                        {
                            state.settings.layout = "side".into();
                        }
                    }
                    state
                }
                Err(error) => {
                    eprintln!(
                        "GXboard: ignoring invalid store {}: {error}",
                        path.display()
                    );
                    Self {
                        load_error: Some(error.to_string()),
                        ..Self::default()
                    }
                }
            },
            // 只有所有历史文件均不存在才采用青也的初始外观。旧数据缺字段时仍按当时的默认值反序列化。
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::fresh(),
            Err(e) => Self {
                load_error: Some(e.to_string()),
                ..Self::default()
            },
        }
    }

    pub fn save(&self) -> Result<(), String> {
        if let Some(error) = &self.load_error {
            return Err(format!("现有数据无法读取，原文件已保留。{error}"));
        }
        let dir = Self::store_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(tmp.as_file_mut(), self).map_err(|e| e.to_string())?;
        tmp.as_file().sync_all().map_err(|e| e.to_string())?;
        tmp.persist(Self::store_path()).map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod appearance_tests {
    use super::*;

    #[test]
    fn first_run_and_legacy_defaults_are_separate() {
        let fresh = PersistentState::fresh().settings;
        assert_eq!(
            (
                fresh.theme.as_str(),
                fresh.accent.as_str(),
                fresh.layout.as_str()
            ),
            ("dark", "ink", "top")
        );
        let old: PersistentState = serde_json::from_str("{}").unwrap();
        assert_eq!(old.settings.layout, "side");
        assert_eq!(old.settings.theme, "light");
        assert_eq!(old.settings.accent, "ink");
    }

    #[test]
    fn layout_switch_only_changes_the_layout_preference() {
        // 使用内存样本，不依赖当前 Windows 用户的连接、令牌或笔记库。
        let sample = serde_json::json!({
            "settings":{"layout":"side","theme":"system","accent":"#123456","reduced_motion":true},
            "quick_tools":["sql","monitor"], "pinned_connections":["qa"],
            "databases":[{"id":"qa","name":"较长的中文连接名称 · SQLite","kind":"sqlite"}],
            "notes":[{"id":"note","title":"青也","body":"清单"}],
            "software":[]
        });
        let mut state: PersistentState = serde_json::from_value(sample).unwrap();
        for layout in ["top", "bottom", "side"] {
            state.settings.layout = layout.into();
            state = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
            assert_eq!(state.settings.layout, layout);
            assert!(state.settings.reduced_motion);
            assert_eq!(state.settings.theme, "system");
            assert_eq!(state.settings.accent, "#123456");
            assert_eq!(state.notes[0].body, "清单");
            assert_eq!(state.databases[0].id, "qa");
            assert!(state.pinned_connections.contains("qa"));
            assert_eq!(state.quick_tools, ["sql", "monitor"]);
            assert!(state.software.is_some());
        }
    }
}
