use super::{state::InputId, *};
use crate::store::{ChatMessage, Note};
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
mod composer;
mod database;
mod extras;
mod jobs;
mod pages;
mod registry;
mod runtime;
mod settings;
#[cfg(test)]
mod tests;
mod transcript;
mod ui;
use registry::*;
use registry::{Action, Resource};
type Stop = Arc<AtomicBool>;
type Output = Result<String, String>;
type Work = Box<dyn FnOnce() -> Output + Send>;
pub(super) type Composer = std::rc::Rc<std::cell::RefCell<Option<WeakEntity<TextareaState>>>>;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
pub enum Layout {
    #[default]
    Dock,
    Float,
    Full,
}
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
            Self::Auto => "常规修改自动执行，额外的高风险操作仍需确认",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    layout: Layout,
    width: f32,
    height: f32,
    mode: Mode,
    #[serde(default, with = "crate::secrets")]
    pending: String,
    grants: HashSet<String>,
    rules: std::collections::BTreeMap<String, String>,
    recent: Vec<String>,
    pub(super) verified: String,
    plain: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            layout: Layout::Dock,
            width: 502.,
            height: 680.,
            mode: Mode::Ask,
            pending: String::new(),
            grants: HashSet::new(),
            rules: Default::default(),
            recent: vec![],
            verified: String::new(),
            plain: false,
        }
    }
}
#[derive(Default)]
pub(super) struct Assistant {
    pub generation: u64,
    pub composer: Composer,
    pub follow: bool,
    pub task: Option<Run>,
    expanded: HashSet<usize>,
    detail: HashSet<(usize, usize)>,
    refs: Vec<Resource>,
    cursor: usize,
    dismissed: bool,
    hint_off: bool,
    menu: &'static str,
    drag: Option<(f32, f32, f32, f32, bool)>,
    probe: String,
    checking: bool,
    scope: Option<Resource>,
    previous: Option<Layout>,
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
    running: Option<Action>,
    executed: HashSet<String>,
    manual: bool,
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
fn digest(s: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn redact(text: &str) -> String {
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
        ("suite" | "request", 4) => 3,
        ("software", 5) => 4,
        ("tool", 6) => 5,
        ("notes", 7) => 6,
        ("section", 8) => 7,
        ("page", 3) if r.label == "终端" => 0,
        ("page", 4) if r.label == "接口测试" => 3,
        ("page", 5) if r.label == "软件" => 4,
        ("page", 6) if r.label == "工具箱" => 5,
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
pub(super) fn recover(state: &mut PersistentState) {
    migrate_trace_pages(state);
    let pending = std::mem::take(&mut state.assistant.pending);
    if !pending.is_empty() {
        state.messages.push(ChatMessage{from_user:false,content:format!("上次任务中断，以下操作缺少完成回执，请检查目标状态。系统不会自动重试。\n\n{pending}"),trace:String::new(),endpoint:String::new()})
    }
}
impl GxboardApp {
    fn endpoint(&self) -> String {
        let s = &self.state.settings;
        if !s.ai_acp.is_empty() {
            return digest(&format!("acp/{}", s.ai_acp));
        }
        if !s.ai_active.is_empty() && s.ai_active != "legacy" {
            return digest(&format!(
                "{}\n{}\n{}",
                s.ai_active, s.ai_base_url, s.ai_model
            ));
        }
        digest(&format!(
            "{}\n{}",
            s.ai_base_url.trim().trim_end_matches('/'),
            s.ai_model.trim()
        ))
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
    fn new_note(&mut self, text: &str) -> String {
        let (title, body) = text.split_once('\n').unwrap_or((text, ""));
        let id = uuid::Uuid::new_v4().to_string();
        self.state.notes.insert(
            0,
            Note {
                id: id.clone(),
                title: clip(title.trim(), 100),
                body: body.to_owned(),
                quiet_xml: None,
            },
        );
        id
    }
    fn focus_resource(&mut self, r: &Resource, cx: &mut Context<Self>) {
        if self.nav_locked() {
            return;
        }
        let follow = self.features.assistant.follow;
        self.visit_page(r.page, cx);
        if !r.id.is_empty() {
            match r.kind.as_str() {
                "database" if self.features.db.selected.as_ref() != Some(&r.id) => {
                    self.open_database(&r.id, false, cx)
                }
                "server" => self.ssh_select(&r.id, cx),
                "notes" => self.note_select(&r.id, cx),
                "suite" => {
                    self.features.api.tab = 3;
                    self.features.api.suite_selected = Some(r.id.clone())
                }
                "request" => {
                    if let Ok(step) = self.saved_request(&r.id) {
                        self.features.api.tab = 1;
                        self.library_request(&step, r.id.split_once('/').map(|v| v.0.into()), cx)
                    }
                }
                "software" => self.features.forms.software_search = r.label.clone(),
                "section" => {
                    self.settings_open_section(r.id.parse::<usize>().unwrap_or_default().min(5), cx)
                }
                _ => {}
            }
        }
        self.features.assistant.follow = follow;
        if self.state.assistant.layout == Layout::Full {
            self.state.assistant.layout = Layout::Dock
        }
        cx.notify()
    }
}
