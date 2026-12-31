use chrono::{DateTime, FixedOffset, Local, SecondsFormat, TimeDelta};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const SCHEMA: u8 = 1;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub kind: String,
    pub platform: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

impl Device {
    pub fn new(kind: &str, platform: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            platform: platform.to_owned(),
            id: None,
        }
    }

    pub fn label(&self) -> String {
        let kind = match self.kind.as_str() {
            "computer" => "电脑",
            "phone" => "手机",
            "tablet" => "平板",
            "wearable" => "穿戴设备",
            other => other,
        };
        format!("{} · {kind}", self.platform)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operation {
    pub verb: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Browsing,
    Documents,
    Development,
    Communication,
    Creation,
    Media,
    Tools,
    Other,
    Timeline,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Browsing => "网页浏览",
            Self::Documents => "文档阅读",
            Self::Development => "开发",
            Self::Communication => "沟通",
            Self::Creation => "创作",
            Self::Media => "影音",
            Self::Tools => "工具",
            Self::Other => "其他应用",
            Self::Timeline => "记录节点",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Operation,
    Event,
    App,
    Site,
    Document,
    Workspace,
    ContentChanged,
    ProjectStarted,
    Mark,
    Pause,
    Resume,
    Idle,
    Return,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Operation | Self::Event => "操作",
            Self::App => "使用",
            Self::Site => "浏览",
            Self::Document => "查看文档",
            Self::Workspace => "查看项目",
            Self::ContentChanged => "内容切换",
            Self::ProjectStarted => "项目开始监听",
            Self::Mark => "标记重点",
            Self::Pause => "暂停记录",
            Self::Resume => "继续记录",
            Self::Idle => "进入空闲",
            Self::Return => "恢复活动",
        }
    }

    pub fn foreground(self) -> bool {
        matches!(
            self,
            Self::Operation
                | Self::App
                | Self::Site
                | Self::Document
                | Self::Workspace
                | Self::ContentChanged
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Adapter,
    Accessibility,
    Foreground,
    Browser,
    WindowTitle,
    Screen,
    TcpListener,
    Manual,
    Inactivity,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Adapter => "设备事件",
            Self::Accessibility => "辅助功能",
            Self::Foreground => "前台应用",
            Self::Browser => "网页地址",
            Self::WindowTitle => "窗口标题",
            Self::Screen => "画面变化",
            Self::TcpListener => "新增监听",
            Self::Manual => "手动操作",
            Self::Inactivity => "空闲检测",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    pub action: Action,
    pub category: Category,
    pub source: Source,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<Operation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visible_text: Vec<String>,
}

impl Activity {
    pub fn new(action: Action, category: Category, source: Source, app: &str) -> Self {
        Self {
            action,
            category,
            source,
            app: app.to_owned(),
            domain: None,
            document: None,
            project: None,
            port: None,
            title: None,
            location: None,
            visible_text: Vec::new(),
            operation: None,
            labels: Vec::new(),
        }
    }

    pub fn point(action: Action) -> Self {
        let source = if matches!(action, Action::Idle | Action::Return) {
            Source::Inactivity
        } else {
            Source::Manual
        };
        Self::new(action, Category::Timeline, source, "")
    }

    pub fn subject(&self) -> String {
        if let Some(target) = self.operation.as_ref().and_then(|o| o.target.as_ref()) {
            return target.clone();
        }
        let mut title = match (&self.domain, &self.document, &self.project) {
            (Some(host), _, _) => self.title.clone().unwrap_or_else(|| host.clone()),
            (_, Some(file), Some(project)) => format!("{project} / {file}"),
            (_, Some(file), _) => file.clone(),
            (_, _, Some(project)) => project.clone(),
            _ => self.title.clone().unwrap_or_else(|| self.app.clone()),
        };
        if let Some(port) = self.port {
            title.push_str(&format!(" · :{port}"));
        }
        title
    }

    pub fn description(&self) -> String {
        let subject = self.subject();
        let mut description = self.verb().to_owned();
        if !subject.is_empty() {
            description.push_str(&format!(" · {subject}"));
        }
        if let Some(result) = self.operation.as_ref().and_then(|o| o.outcome.as_ref()) {
            description.push_str(&format!(" · {result}"));
        }
        description
    }

    pub fn verb(&self) -> &str {
        self.operation
            .as_ref()
            .map_or(self.action.label(), |o| &o.verb)
    }

    pub fn tags(&self) -> Vec<String> {
        let mut tags = vec![format!("分类/{}", self.category.label())];
        if !self.app.is_empty() {
            tags.push(format!("应用/{}", self.app));
        }
        if let Some(site) = &self.domain {
            tags.push(format!("网站/{site}"));
        }
        let target = self.operation.as_ref().and_then(|op| op.target.as_ref());
        if let Some(title) = self.title.as_ref().or(target) {
            tags.push(format!("内容/{title}"));
        }
        if let Some(name) = &self.document {
            tags.push(format!("文档/{name}"));
            if let Some((_, ext)) = name.rsplit_once('.')
                && (1..=10).contains(&ext.len())
                && ext.bytes().all(|c| c.is_ascii_alphanumeric())
            {
                tags.push(format!("格式/{}", ext.to_lowercase()));
            }
        }
        if let Some(project) = &self.project {
            tags.push(format!("项目/{project}"));
        }
        tags.push(format!("动作/{}", self.verb()));
        tags.extend(self.labels.iter().map(|label| format!("主题/{label}")));
        tags
    }

    fn validate(&self) -> anyhow::Result<()> {
        use anyhow::ensure;
        if !self.app.is_empty() {
            check_text(&self.app, 128)?;
        }
        for field in [
            &self.title,
            &self.domain,
            &self.location,
            &self.document,
            &self.project,
        ]
        .into_iter()
        .flatten()
        {
            check_text(field, 512)?;
        }
        ensure!(self.port != Some(0), "端口号无效");
        ensure!(
            self.labels.len() <= 16 && self.visible_text.len() <= 8,
            "主题或画面文字过多"
        );
        for (i, label) in self.labels.iter().enumerate() {
            check_text(label, 64)?;
            ensure!(!self.labels[..i].contains(label), "主题重复");
        }
        for text in &self.visible_text {
            check_text(text, 256)?;
        }
        ensure!(
            matches!(self.action, Action::Operation | Action::Event) == self.operation.is_some(),
            "通用操作需要指定动作"
        );
        if let Some(op) = &self.operation {
            check_text(&op.verb, 64)?;
            for text in [&op.target, &op.outcome].into_iter().flatten() {
                check_text(text, 256)?;
            }
        }
        ensure!(
            !self.action.foreground() || self.operation.is_some() || !self.subject().is_empty(),
            "缺少前台活动对象"
        );
        Ok(())
    }
}

fn check_text(text: &str, max: usize) -> anyhow::Result<()> {
    anyhow::ensure!(
        !text.trim().is_empty()
            && text.chars().count() <= max
            && !text.chars().any(|c| c.is_control()
                || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')),
        "字段为空、过长或包含控制字符"
    );
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub seq: usize,
    pub offset_ms: u64,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub scene_changes: u32,
    #[serde(flatten)]
    pub activity: Activity,
    #[serde(default)]
    pub tags: Vec<String>,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

impl Node {
    pub fn identify(&mut self, activity: Activity) {
        self.tags = activity.tags();
        self.activity = activity;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Recording,
    Completed,
    Interrupted,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub schema_version: u8,
    pub device: Device,
    pub id: String,
    pub started_at: String,
    pub elapsed_ms: u64,
    pub status: Status,
    pub nodes: Vec<Node>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self::for_device(Device::new("computer", std::env::consts::OS))
    }

    pub fn for_device(device: Device) -> Self {
        Self {
            schema_version: SCHEMA,
            device,
            id: Uuid::new_v4().to_string(),
            started_at: Local::now().to_rfc3339_opts(SecondsFormat::Millis, false),
            elapsed_ms: 0,
            status: Status::Recording,
            nodes: vec![],
        }
    }

    pub fn from_json(bytes: &[u8]) -> anyhow::Result<Self> {
        let mut session: Self =
            serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))?;
        for node in &mut session.nodes {
            if node.tags.is_empty() {
                node.tags = node.activity.tags();
            }
        }
        session.validate()?;
        Ok(session)
    }

    pub fn start(&self) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(&self.started_at).expect("validated session date")
    }

    pub fn at(&self, offset: u64) -> DateTime<FixedOffset> {
        self.start() + TimeDelta::milliseconds(offset as i64)
    }

    pub fn push(&mut self, offset_ms: u64, activity: Activity) -> usize {
        let index = self.nodes.len();
        self.nodes.push(Node {
            seq: index + 1,
            offset_ms,
            duration_ms: 0,
            scene_changes: 0,
            tags: activity.tags(),
            activity,
        });
        index
    }

    pub fn focus_ms(&self) -> u64 {
        self.nodes.iter().map(|n| n.duration_ms).sum()
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        use anyhow::ensure;
        ensure!(self.schema_version == SCHEMA, "记录版本不支持");
        check_text(&self.device.kind, 64)?;
        check_text(&self.device.platform, 64)?;
        if let Some(id) = &self.device.id {
            check_text(id, 128)?;
        }
        ensure!(
            Uuid::try_parse(&self.id)?.to_string() == self.id,
            "会话编号无效"
        );
        let start = DateTime::parse_from_rfc3339(&self.started_at)?;
        let ts = self.started_at.as_bytes();
        let suffix = ts
            .iter()
            .skip(19)
            .take_while(|c| c.is_ascii_digit() || **c == b'.')
            .count();
        ensure!(
            matches!(ts.get(10), Some(b'T' | b't'))
                && suffix <= 4
                && start.timestamp_subsec_millis() < 1000,
            "需要包含时区且精确到秒或毫秒的 RFC 3339 时间"
        );
        let span = TimeDelta::try_milliseconds(self.elapsed_ms.try_into()?)
            .and_then(|delta| start.checked_add_signed(delta));
        ensure!(
            span.is_some() && self.elapsed_ms <= 366 * 86_400_000,
            "记录时长无效"
        );
        let (mut previous, mut end) = (0, 0);
        let mut paused = false;
        let mut idle = false;
        for (i, node) in self.nodes.iter().enumerate() {
            node.activity.validate()?;
            let at = node.offset_ms;
            ensure!(node.seq == i + 1 && at >= previous, "节点顺序无效");
            ensure!(
                at <= self.elapsed_ms && node.duration_ms <= self.elapsed_ms - at,
                "节点时间越界"
            );
            match node.activity.action {
                Action::Pause if !paused && at >= end => {
                    paused = true;
                    idle = false;
                }
                Action::Resume if paused => paused = false,
                Action::Idle if !paused && !idle && at >= end => idle = true,
                Action::Return if idle && !paused => idle = false,
                Action::Pause | Action::Resume | Action::Idle | Action::Return => {
                    anyhow::bail!("暂停或空闲边界无效")
                }
                Action::Mark if !paused => {}
                _ => ensure!(!paused && !idle, "暂停或空闲期间不能记录操作"),
            }
            if node.activity.action.foreground() {
                ensure!(end <= at, "前台时间重叠");
                end = at + node.duration_ms;
            } else {
                ensure!(
                    node.duration_ms == 0 && node.scene_changes == 0,
                    "标记不应占用前台时间或画面变化"
                );
            }
            ensure!(node.tags == node.activity.tags(), "节点标签不匹配");
            previous = at;
        }
        Ok(())
    }
}

pub fn clock(ms: u64) -> String {
    let sec = ms / 1000;
    format!("{:02}:{:02}:{:02}", sec / 3600, (sec / 60) % 60, sec % 60)
}

pub fn duration(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0 if ms > 0 => "不足 1 秒".into(),
        0..60 => format!("{s} 秒"),
        60..3600 => format!("{} 分 {:02} 秒", s / 60, s % 60),
        _ => format!("{} 小时 {:02} 分", s / 3600, s / 60 % 60),
    }
}
