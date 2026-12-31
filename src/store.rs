//! Local persistence for GXboard features.
//!
//! State is replaced atomically. Sensitive fields are bound to the Windows user.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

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
    pub tray_enabled: bool,
    pub launch_at_startup: bool,
    pub ai_provider: String,
    pub ai_configured: bool,
    pub ai_base_url: String,
    pub ai_model: String,
    #[serde(with = "crate::secrets")]
    pub ai_api_key: String,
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
            tray_enabled: true,
            launch_at_startup: false,
            ai_profiles: vec![],
            ai_active: String::new(),
            ai_acp: String::new(),
            ai_provider: "deepseek".to_string(),
            ai_configured: false,
            ai_base_url: "https://api.deepseek.com".to_string(),
            ai_model: "deepseek-flash".to_string(),
            ai_api_key: String::new(),
        }
    }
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
    pub env_history: String,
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
    pub publishing: crate::publishing::Settings,
    pub tunnels: Vec<TunnelProfile>,
    #[serde(skip)]
    pub load_error: Option<String>,
    pub settings: Settings,
    pub notes: Vec<Note>,
    pub monitors: Vec<Monitor>,
    pub ssh_profiles: Vec<SshProfile>,
    pub tcp_settings: Vec<crate::projects::PortSettings>,
    pub sites: Vec<SiteProfile>,
}

impl PersistentState {
    pub fn store_dir() -> PathBuf {
        #[cfg(all(test, feature = "workspace-tests"))]
        let base = {
            // 虚拟窗口也会记录最近使用，测试线程不读取或更新日常工作区。
            thread_local! {
                static ROOT: tempfile::TempDir = tempfile::tempdir().expect("temporary test workspace");
            }
            ROOT.with(|dir| dir.path().to_path_buf())
        };
        #[cfg(not(all(test, feature = "workspace-tests")))]
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        // 旧版本迁移、草稿和证书目录都从同一根路径派生。
        // 开发版不读取正式配置，也不通过修改 LOCALAPPDATA 影响外部进程。
        base.join(if crate::DEVELOPMENT {
            "GXboard-dev"
        } else {
            "GXboard"
        })
    }

    pub fn store_path() -> PathBuf {
        // 新版不再读取数据库、接口与软件凭据。另存新版配置，保留旧文件供回退。
        Self::store_dir().join("state-v9.json")
    }

    fn fresh() -> Self {
        Self {
            // 首次启动沿用 Settings 的黑白强调色，历史用户仍可保留选择的色板。
            settings: Settings {
                theme: "dark".into(),
                layout: "bottom".into(),
                display_name: "青也".into(),
                ..Settings::default()
            },
            ..Self::default()
        }
    }

    pub fn load() -> Self {
        let mut path = Self::store_path();
        for fallback in [
            "state-v8.json",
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
                        && !path.ends_with("state-v8.json")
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
            ("dark", "ink", "bottom")
        );
        let old: PersistentState = serde_json::from_str("{}").unwrap();
        assert_eq!(old.settings.layout, "side");
        assert_eq!(old.settings.theme, "light");
        assert_eq!(old.settings.accent, "ink");
    }

    #[cfg(feature = "workspace-tests")]
    #[test]
    fn migrating_v8_retains_user_data_without_copying_removed_features() {
        let directory = PersistentState::store_dir();
        std::fs::create_dir_all(&directory).unwrap();
        let previous = directory.join("state-v8.json");
        let sample = serde_json::json!({
            "settings":{"layout":"top","theme":"dark","accent":"ink"},
            "notes":[{"id":"n1","title":"保留","body":"正文"}],
            "ssh_profiles":[{"id":"s1","name":"本地测试"}],
            "databases":[{"password":{"dpapi":"invalid-legacy-credential"}}],
            "api_suites":[{"steps":[{"headers":"old-secret"}]}],
            "software":[{"id":"example"}],
            "favorite_tools":["old-tool"]
        });
        let original = serde_json::to_vec(&sample).unwrap();
        std::fs::write(&previous, &original).unwrap();
        let state = PersistentState::load();
        assert_eq!(state.settings.layout, "top");
        assert_eq!(state.notes[0].body, "正文");
        assert_eq!(state.ssh_profiles[0].name, "本地测试");
        state.save().unwrap();
        assert_eq!(std::fs::read(previous).unwrap(), original);
        let saved = std::fs::read_to_string(PersistentState::store_path()).unwrap();
        let json = serde_json::from_str::<serde_json::Value>(&saved).unwrap();
        for key in ["databases", "api_suites", "software", "favorite_tools"] {
            assert!(json.get(key).is_none());
        }
        assert!(!saved.contains("old-secret"));
    }

    #[test]
    fn layout_switch_only_changes_the_layout_preference() {
        // 使用内存样本，不依赖当前 Windows 用户的连接、令牌或笔记库。
        let sample = serde_json::json!({
            "settings":{"layout":"side","theme":"system","accent":"#123456","reduced_motion":true},
            "quick_tools":["live","monitor"], "pinned_connections":["qa"],
            "ssh_profiles":[{"id":"qa","name":"较长的中文连接名称 · SSH"}],
            "notes":[{"id":"note","title":"青也","body":"清单"}]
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
            assert!(state.pinned_connections.contains("qa"));
            assert_eq!(state.quick_tools, ["live", "monitor"]);
            assert_eq!(state.ssh_profiles[0].id, "qa");
        }
    }
}
