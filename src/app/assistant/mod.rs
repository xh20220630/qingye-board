use super::{state::InputId, *};
use crate::store::{ChatMessage, Note, Settings};
use gpui_component::input::TextareaState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
mod bookmarks;
mod catalog;
mod composer;
mod extras;
mod intent;
mod jobs;
mod pages;
mod registry;
mod runtime;
mod settings;
mod sound;
mod speech;
#[cfg(test)]
mod tests;
mod transcript;
mod ui;
mod voice;
mod voice_ui;
use registry::*;
use registry::{Action, Resource};
pub(super) use ui::orb;
type Stop = Arc<AtomicBool>;
type Output = Result<String, String>;
type Work = Box<dyn FnOnce() -> Output + Send>;
pub(super) type Composer = std::rc::Rc<std::cell::RefCell<Option<WeakEntity<TextareaState>>>>;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
pub enum Mode {
    ReadOnly,
    #[default]
    Ask,
    Auto,
}
impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::ReadOnly => "只读",
            Self::Ask => "确认执行",
            Self::Auto => "自动执行",
        }
    }
    fn desc(self) -> &'static str {
        match self {
            Self::ReadOnly => "只查询和分析，禁止写入",
            Self::Ask => "变更前合并确认，一次任务最多弹窗一次",
            Self::Auto => {
                "常规操作、页面跳转和清单查询自动执行。向模型返回命令、资源名称和所选或明确查询的书签。敏感明细与高风险操作仍需确认"
            }
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    mode: Mode,
    #[serde(default, with = "crate::secrets")]
    pending: String,
    grants: HashSet<String>,
    rules: std::collections::BTreeMap<String, String>,
    recent: Vec<String>,
    pub(super) verified: String,
    pub(super) plain: bool,
    auto_read: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            mode: Mode::Ask,
            pending: String::new(),
            grants: HashSet::new(),
            rules: Default::default(),
            recent: vec![],
            verified: String::new(),
            plain: false,
            auto_read: false,
        }
    }
}
#[derive(Default)]
pub(super) struct Assistant {
    pub generation: u64,
    pub composer: Composer,
    pub follow: bool,
    pub task: Option<Run>,
    voice: Option<voice::Voice>,
    sounds: sound::Library,
    pending_reading: Option<String>,
    expanded: HashSet<usize>,
    detail: HashSet<(usize, usize)>,
    refs: Vec<Resource>,
    bookmark_loading: Option<(String, uuid::Uuid)>,
    cursor: usize,
    dismissed: bool,
    hint_off: bool,
    menu: &'static str,
    pub(super) visible: bool,
    history: bool,
    scroll: ScrollHandle,
    conversation_visible: bool,
    pub(super) unread: bool,
    return_focus: Option<(DesktopApp, WeakFocusHandle)>,
    probe: String,
    checking: bool,
    scope: Option<Resource>,
    error: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Step {
    title: String,
    detail: String,
    ok: bool,
    ms: u128,
    target: Resource,
    #[serde(default)]
    time: String,
}
#[derive(Default)]
pub(super) struct Run {
    id: String,
    request: String,
    endpoint: String,
    messages: Vec<Value>,
    tools: bool,
    refs: Vec<Resource>,
    loaded: HashSet<usize>,
    instructions: HashSet<String>,
    queue: VecDeque<Action>,
    steps: Vec<Step>,
    partial: String,
    stop: Stop,
    rounds: usize,
    dialog_shown: bool,
    pub review: bool,
    modal: bool,
    sharing: Vec<Share>,
    approved_results: HashSet<String>,
    running: Option<Action>,
    executed: HashSet<String>,
    manual: bool,
    voice: bool,
    private_result: bool,
    searched_bookmarks: bool,
    pub waiting: bool,
    declined: bool,
    remember: bool,
}
struct Share {
    call: String,
    grant: String,
    title: String,
    data: String,
    checked: bool,
}
fn clip(s: &str, limit: usize) -> String {
    let mut it = s.chars();
    let mut text: String = it.by_ref().take(limit).collect();
    if it.next().is_some() {
        text.push_str("\n… 内容已截断")
    }
    text
}
fn table(header: &[String], rows: &[Vec<String>]) -> String {
    let cells = |values: &[String]| {
        format!(
            "| {} |\n",
            values
                .iter()
                .take(24)
                .map(|v| clip(v, 300).replace('|', "\\|").replace(['\n', '\r'], " "))
                .collect::<Vec<_>>()
                .join(" | ")
        )
    };
    let mut out = format!(
        "{}{}",
        cells(header),
        cells(&vec!["---".into(); header.len().min(24)])
    );
    let tail = format!("\n已取 {} 行 · 最多展示 100 行，24 列\n", rows.len());
    for row in rows.iter().take(100) {
        out.push_str(&cells(row));
        if out.len() > 64000 {
            break;
        }
    }
    out.push_str(&tail);
    out
}

fn digest(s: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub(super) fn redact(text: &str) -> String {
    use std::sync::LazyLock;
    static PATTERN: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?i)(?:\b(?:authorization|cookie|password|passwd|secret|access[_-]?token|api[_-]?key|token|密钥|密码)["']?\s*[:=]\s*|bearer\s+|sk-)[^\r\n,}]+"#).unwrap()
    });
    PATTERN.replace_all(text, "[敏感字段已隐藏]").into_owned()
}
fn tool_response(id: &str, data: &str) -> Value {
    json!({"role":"tool","tool_call_id":id,"content":data})
}
fn migrate_resource_page(r: &mut Resource) -> bool {
    let page = match (r.kind.as_str(), r.page) {
        ("terminal", 3) => 0,
        ("notes", 7) => 6,
        ("section", 8) => 7,
        ("page", 3) if r.label == "终端" => 0,
        ("page", 7) if r.label == "笔记" => 6,
        ("page", 8) if r.label == "设置" => 7,
        _ => return false,
    };
    r.page = page;
    true
}
fn migrate_trace_pages(state: &mut PersistentState) {
    for message in state
        .messages
        .iter_mut()
        .chain(state.conversations.iter_mut().flatten())
    {
        if message.trace.is_empty() {
            continue;
        }
        let Ok(mut steps) = serde_json::from_str::<Vec<Step>>(&message.trace) else {
            continue;
        };
        let mut changed = false;
        for step in &mut steps {
            changed |= migrate_resource_page(&mut step.target);
        }
        if changed && let Ok(trace) = serde_json::to_string(&steps) {
            message.trace = trace;
        }
    }
}
fn legacy_endpoint(s: &Settings) -> String {
    digest(&format!(
        "{}\n{}",
        s.ai_base_url.trim().trim_end_matches('/'),
        s.ai_model.trim()
    ))
}

fn model_endpoint(s: &Settings) -> String {
    if !s.ai_acp.is_empty() {
        return digest(&format!("acp/{}", s.ai_acp));
    }
    if s.ai_active.is_empty() || s.ai_active == "legacy" {
        return legacy_endpoint(s);
    }
    digest(&format!(
        "{}\n{}\n{}",
        s.ai_active, s.ai_base_url, s.ai_model
    ))
}

fn migrate_model_capability(state: &mut PersistentState) {
    let s = &state.settings;
    // 旧版只按接口和模型记录能力。仅在唯一配置完全吻合时迁移检测结果，不迁移历史或数据授权。
    if let [profile] = s.ai_profiles.as_slice()
        && s.ai_configured
        && s.ai_acp.is_empty()
        && !s.ai_active.is_empty()
        && s.ai_active != "legacy"
        && profile.id == s.ai_active
        && profile.base == s.ai_base_url
        && profile.model == s.ai_model
        && profile.key == s.ai_api_key
        && !s.ai_model.trim().is_empty()
        && !s.ai_base_url.trim().is_empty()
        && state.assistant.verified == legacy_endpoint(s)
    {
        state.assistant.verified = model_endpoint(s);
    }
}

pub(super) fn recover(state: &mut PersistentState) {
    migrate_model_capability(state);
    migrate_trace_pages(state);
    let pending = std::mem::take(&mut state.assistant.pending);
    if !pending.is_empty() {
        state.messages.push(ChatMessage{from_user:false,content:format!("上次任务中断，以下操作缺少完成回执，请检查目标状态。系统不会自动重试。\n\n{pending}"),trace:String::new(),endpoint:String::new()})
    }
}
impl GxboardApp {
    fn endpoint(&self) -> String {
        model_endpoint(&self.state.settings)
    }
    fn chat_url(&self) -> String {
        let base = self.state.settings.ai_base_url.trim().trim_end_matches('/');
        if base.ends_with("/chat/completions") {
            base.into()
        } else {
            format!("{base}/chat/completions")
        }
    }
    fn granted(&self) -> bool {
        self.state.settings.ai_acp.is_empty() && self.state.assistant.verified == self.endpoint()
    }
    fn new_note(&mut self, text: &str) -> Result<String, String> {
        let (title, body) = text.split_once('\n').unwrap_or((text, ""));
        let id = uuid::Uuid::new_v4().to_string();
        self.save_assistant_note(Note {
            id: id.clone(),
            title: clip(title.trim(), 100),
            body: body.to_owned(),
            quiet_xml: None,
        })?;
        Ok(id)
    }
    fn focus_resource(&mut self, r: &Resource, cx: &mut Context<Self>) {
        if !r.can_open() || self.nav_locked() {
            return;
        }
        let follow = self.features.assistant.follow;
        self.visit_page(r.page, cx);
        if !r.id.is_empty() {
            match r.kind.as_str() {
                "server" => self.ssh_select(&r.id, cx),
                "notes" => self.note_select(&r.id, cx),
                "section" => self.settings_open_section(
                    r.id.parse::<usize>()
                        .unwrap_or_default()
                        .min(SECTIONS.len() - 1),
                    cx,
                ),
                _ => {}
            }
        }
        self.features.assistant.follow = follow;
        cx.notify()
    }
}
