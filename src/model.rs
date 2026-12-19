use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct LogFile {
    pub name: String,
    pub label: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SoftwareVersion {
    pub version: String,
    pub label: String,
    pub url: String,
    pub installed: bool,
    pub active: bool,
    pub running: bool,
    pub port: Option<u16>,
    pub install_dir: String,
    pub bin_path: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Software {
    pub brew_formula: Option<String>,
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub website: String,
    pub is_service: bool,
    pub default_port: Option<u16>,
    pub running: bool,
    pub active_version: Option<String>,
    pub running_version: Option<String>,
    pub has_config: bool,
    pub config_path: Option<String>,
    pub log_files: Vec<LogFile>,
    pub versions: Vec<SoftwareVersion>,
    pub supports_auth: bool,
    pub console_url: Option<String>,
}

impl Software {
    /// Mirrors Xboard's `O(t)` helper: installed when at least one version is installed.
    pub fn installed(&self) -> bool {
        self.versions.iter().any(|v| v.installed)
    }

    pub fn installed_versions(&self) -> Vec<&SoftwareVersion> {
        self.versions.iter().filter(|v| v.installed).collect()
    }

    pub fn running_versions(&self) -> Vec<&SoftwareVersion> {
        self.versions.iter().filter(|v| v.running).collect()
    }

    /// Mirrors the original `B1(t)` version-label logic used in the card footer.
    pub fn version_label(&self) -> String {
        let running = self.running_versions();
        if running.len() > 1 {
            return format!("{} 个版本", running.len());
        }

        let version = if self.running {
            self.running_version
                .clone()
                .or_else(|| running.first().map(|v| v.version.clone()))
        } else if self.installed() {
            self.active_version.clone()
        } else {
            self.versions.first().map(|v| v.version.clone())
        };

        let Some(version) = version else {
            return String::new();
        };
        if version.starts_with("system:") || version == "system" || version.is_empty() {
            "系统版本".to_string()
        } else if version.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            format!("v{version}")
        } else {
            version.to_string()
        }
    }

    /// Mirrors the original `Q1(t)` port label, e.g. `:8082` or `:8080 · :8081`.
    pub fn running_port_label(&self) -> String {
        let ports: Vec<u16> = self
            .running_versions()
            .into_iter()
            .filter_map(|v| v.port.filter(|p| *p > 0))
            .collect();
        if !ports.is_empty() {
            ports
                .iter()
                .map(|p| format!(":{p}"))
                .collect::<Vec<_>>()
                .join(" · ")
        } else if let Some(port) = self.default_port {
            format!(":{port}")
        } else {
            String::new()
        }
    }

    /// Mirrors the original installed-state text on a card.
    pub fn state_label(&self) -> Option<String> {
        if self.running {
            let ports = self.running_port_label();
            if ports.is_empty() {
                Some("运行中".to_string())
            } else {
                Some(format!("运行中 {ports}"))
            }
        } else if self.installed() {
            Some(if self.is_service {
                "已停止".to_string()
            } else {
                "已安装".to_string()
            })
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    All,
    Installed,
    Running,
}

impl StatusFilter {
    pub const ALL: [StatusFilter; 3] = [Self::All, Self::Installed, Self::Running];

    pub fn label(&self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Installed => "已安装",
            Self::Running => "运行中",
        }
    }
}

pub const CATEGORIES: &[(&str, &str)] = &[
    ("all", "全部分类"),
    ("web", "Web 服务器"),
    ("database", "数据库服务器"),
    ("cache_mq", "缓存 & 消息队列"),
    ("runtime", "语言 & 运行时"),
    ("ai_coding", "AI 编码"),
    ("storage", "对象存储"),
];

pub fn load_catalog() -> Vec<Software> {
    let catalog: Vec<Software> = serde_json::from_str(include_str!("../assets/catalog.json"))
        .expect("the bundled Xboard catalog must be valid JSON");
    catalog
}
