//! Linux 环境工作区。采集结果只在当前主机内存中存在，变量和进程共用同一份快照。
use super::*;
use gpui_component::{Disableable, button::ButtonVariants, menu::PopupMenuItem};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

mod editor;
mod jobs;
mod usage;
use jobs::{FileReport, Job, Service, ServiceReport};

#[derive(Deserialize)]
struct Definition {
    key: String,
    source: String,
    value: Option<String>,
    line: usize,
}
#[derive(Deserialize)]
struct Process {
    pid: u32,
    start: String,
    name: String,
    user: String,
    links: Option<BTreeMap<String, String>>,
    #[serde(default)]
    context: ProcessContext,
    #[serde(skip)]
    usage: usage::Usage,
}
#[derive(Deserialize, Default)]
struct ProcessContext {
    service: Option<String>,
    container: Option<String>,
    namespace: Option<u64>,
    #[serde(default)]
    pids: Vec<u32>,
}

impl Process {
    fn location(&self) -> String {
        [
            self.context.service.as_deref(),
            self.context.container.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }

    fn matches_query(&self, query: &str) -> bool {
        query.is_empty()
            || format!(
                "{} {} {} {}",
                self.pid,
                self.name,
                self.user,
                self.location()
            )
            .to_lowercase()
            .contains(query)
            || self.context.pids.iter().any(|id| id.to_string() == query)
    }
}
#[derive(Default, Deserialize)]
struct Snapshot {
    #[serde(default)]
    identity: String,
    #[serde(default)]
    boot_id: String,
    #[serde(default)]
    reports: Vec<FileReport>,
    service: Option<ServiceReport>,
    entries: Vec<Definition>,
    files: BTreeMap<String, String>,
    processes: Vec<Process>,
    skipped: usize,
    scanned: bool,
    warnings: Vec<String>,
    host: String,
    user: u32,
    #[serde(skip)]
    index: BTreeMap<String, Links>,
}
#[derive(Default)]
struct Links {
    definitions: Vec<usize>,
    processes: Vec<usize>,
}
impl Snapshot {
    // 仅在采集结束时构建反向索引，避免每次重绘都扫描全部 PID 和环境块。
    fn rebuild(&mut self) {
        self.index.clear();
        for (i, e) in self.entries.iter().enumerate() {
            self.index
                .entry(e.key.clone())
                .or_default()
                .definitions
                .push(i);
        }
        for (i, p) in self.processes.iter().enumerate() {
            if let Some(vars) = &p.links {
                for k in vars.keys() {
                    self.index.entry(k.clone()).or_default().processes.push(i);
                }
            }
        }
    }
}

#[derive(Clone, PartialEq)]
enum Target {
    Key(String),
    Process(usize),
}
#[derive(Clone)]
struct Edit {
    source: String,
    key: String,
    before: Option<String>,
    after: Option<String>,
    revision: String,
}
#[derive(Default, Clone)]
enum Panel {
    #[default]
    Browse,
    Edit(Edit),
    Review,
    History,
    Restart(Service),
}
#[derive(Default)]
pub(super) struct Environment {
    data: Snapshot,
    attempted: bool,
    time: String,
    status: String,
    running: Option<Arc<AtomicBool>>,
    processes: bool,
    selected: Option<Target>,
    history: Vec<Target>,
    panel: Panel,
    queue: Vec<Edit>,
    undo: Vec<Edit>,
    failed: Vec<Edit>,
    services: Vec<Service>,
    stale: bool,
    discard_edit: bool,
    preview_value: Option<usize>,
    // 延时遮罩绑定当次查看，旧计时器不能提前收起下一次查看。
    reveal_id: Option<Arc<()>>,
    edge_page: usize,
    table: bool,
    filter: usize,
}
impl Environment {
    // 离开页面立即恢复掩码。
    pub(super) fn hide_values(&mut self) {
        self.preview_value = None;
    }
}
impl Drop for Environment {
    fn drop(&mut self) {
        if let Some(stop) = &self.running {
            stop.store(true, Ordering::Relaxed)
        }
    }
}

fn cell(text: impl Into<SharedString>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(13.))
        .child(text.into())
}
fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(fg_muted())
        .child(text.into())
}
fn display(value: &str) -> String {
    if value.is_empty() {
        "空字符串".into()
    } else {
        value.into()
    }
}

impl GxboardApp {
    pub(in crate::app) fn unsaved_environment(&self) -> bool {
        let env = &self.features.ops.detail.environment;
        let f = &self.features.forms;
        !env.queue.is_empty()
            || matches!(&env.panel, Panel::Edit(edit)
            if f.env_key != edit.key || f.env_value != edit.before.as_deref().unwrap_or_default())
    }

    pub(super) fn reset_environment(&mut self) {
        self.features.ops.detail.environment = Default::default();
        let f = &mut self.features.forms;
        f.env_key.clear();
        f.env_value.clear();
        f.env_search.clear();
        f.env_source_search.clear();
    }
    pub(super) fn prepare_environment(&mut self, cx: &mut Context<Self>) {
        if self.route != super::super::Route::Ops || self.features.ops.tab != ENV {
            self.features.ops.detail.environment.hide_values();
            return;
        }
        let ops = &self.features.ops;
        if self.route == super::super::Route::Ops
            && ops.tab == ENV
            && ops.detail.server_open
            && !ops.detail.environment.attempted
            && ops
                .selected_ssh
                .as_ref()
                .is_some_and(|id| ops.detail.sessions.contains(id))
        {
            self.collect_env(Job::Read(false), cx);
        }
    }

    fn select_env(&mut self, target: Target, follow: bool, cx: &mut Context<Self>) {
        let env = &mut self.features.ops.detail.environment;
        if !matches!(env.panel, Panel::Browse) || env.running.is_some() {
            return;
        }
        if follow {
            if let Some(old) = env.selected.take() {
                env.history.push(old);
            }
        } else {
            env.history.clear();
        }
        env.edge_page = 0;
        env.selected = Some(target);
        env.hide_values();
        cx.notify()
    }

    /// 主列表始终保持原来的检索条件，关系跳转只更新右栏，返回不会丢失位置。
    fn env_details(&self, target: &Target, cx: &mut Context<Self>) -> AnyElement {
        let env = &self.features.ops.detail.environment;
        let data = &env.data;
        let mut detail = div()
            .id("env-detail")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        crate::ui::mini(
                            "env-up",
                            if env.history.is_empty() {
                                "x"
                            } else {
                                "arrow-left"
                            },
                            if env.history.is_empty() {
                                "关闭详情"
                            } else {
                                "返回上一个节点"
                            },
                        )
                        .on_click(cx.listener(|a, _, _, cx| {
                            let e = &mut a.features.ops.detail.environment;
                            e.edge_page = 0;
                            e.selected = e.history.pop();
                            e.hide_values();
                            cx.notify()
                        })),
                    )
                    .child(caption("启动环境 · 只读快照")),
            );
        let mut items = Vec::new();
        match target {
            Target::Key(key) => {
                let Some(links) = data.index.get(key) else {
                    return detail.into_any_element();
                };
                detail = detail
                    .child(
                        div()
                            .font_family(MONO)
                            .my(px(10.))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_size(px(16.))
                            .child(key.clone()),
                    )
                    .child(caption(format!(
                        "{} 个定义及会话值",
                        links.definitions.len()
                    )));
                for &i in &links.definitions {
                    let e = &data.entries[i];
                    let src = e.source.clone();
                    let mut block = div()
                        .my(px(5.))
                        .bg(inset_color())
                        .p(px(10.))
                        .rounded(px(8.))
                        .child(caption(if e.line > 0 {
                            format!("{} · 第 {} 行", src, e.line)
                        } else {
                            src.clone()
                        }))
                        .child(div().font_family(MONO).text_size(px(13.)).my(px(5.)).child(
                            match &e.value {
                                None => "受保护或动态定义".into(),
                                Some(v) if env.preview_value == Some(i) => display(v),
                                _ => "••••••••".into(),
                            },
                        ));
                    if e.value.is_some() {
                        block = block.child(self.env_eye(i, cx));
                    }
                    if !env.stale
                        && data.files.contains_key(&src)
                        && e.value.is_some()
                        && links
                            .definitions
                            .iter()
                            .filter(|&&j| data.entries[j].source == src)
                            .count()
                            == 1
                    {
                        let other = src.clone();
                        block = block.child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .child(self.icon_action(
                                    ("env-modify", i),
                                    "pencil",
                                    "编辑",
                                    false,
                                    cx,
                                    move |a, cx| a.begin_env_edit(src.clone(), Some(i), false, cx),
                                ))
                                .child(
                                    self.icon_action(
                                        ("env-delete", i),
                                        "trash",
                                        "删除",
                                        false,
                                        cx,
                                        move |a, cx| {
                                            a.begin_env_edit(other.clone(), Some(i), true, cx)
                                        },
                                    )
                                    .ghost(),
                                ),
                        );
                    } else {
                        block = block.child(caption(if e.line == 0 {
                            "新 SSH 会话只读"
                        } else if e.value.is_none() {
                            "受保护或动态定义，不能安全改写"
                        } else if src.contains(".service") {
                            "原服务文件只读，可在新增变量中选择受管覆盖文件"
                        } else {
                            "无写入权限、来源不受支持或存在重复定义"
                        }));
                    }
                    detail = detail.child(block);
                }
                detail = detail.child(
                    caption(if data.scanned {
                        format!("关联 PID · {}   与 SSH 会话比较", links.processes.len())
                    } else {
                        "关联 PID · 未扫描".into()
                    })
                    .my(px(8.)),
                );
                if data.scanned && links.processes.is_empty() {
                    detail = detail.child(caption("本次可读范围未发现"));
                }
                for &i in &links.processes {
                    let p = &data.processes[i];
                    let verdict = p
                        .links
                        .as_ref()
                        .and_then(|l| l.get(key))
                        .cloned()
                        .unwrap_or_default();
                    let mut label = format!("{}  ·  {}", p.pid, p.name);
                    let location = p.location();
                    if !location.is_empty() {
                        label.push_str(&format!(" · {location}"));
                    }
                    items.push((Target::Process(i), label, verdict));
                }
            }
            Target::Process(i) => {
                let p = &data.processes[*i];
                detail = detail
                    .child(
                        div()
                            .text_size(px(16.))
                            .my(px(10.))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .child(format!("{}  ·  PID {}", p.name, p.pid)),
                    )
                    .child(caption(format!("{} · 启动时钟 {} ticks", p.user, p.start)));
                let location = p.location();
                if !location.is_empty() {
                    detail = detail.child(caption(format!("cgroup · {location}")));
                }
                if let Some(ns) = p.context.namespace {
                    detail = detail.child(caption(format!("PID 命名空间 · {ns}")));
                }
                if p.context.pids.len() > 1 {
                    let map = p
                        .context
                        .pids
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(" → ");
                    detail = detail.child(caption(format!("PID 从外到内 · {map}")));
                }
                detail = detail.child(self.usage(*i, cx));
                if let Some(vars) = &p.links {
                    detail = detail.child(
                        caption(format!("启动时携带 {} 项 · 点击查看其他 PID", vars.len()))
                            .my(px(10.)),
                    );
                    for (k, v) in vars {
                        items.push((Target::Key(k.clone()), k.clone(), v.clone()));
                    }
                } else {
                    detail = detail.child(caption("无权限读取启动环境"));
                }
            }
        }
        // 每页最多绘制 24 条分支，避免 PATH 等普遍变量产生数千个控件。
        // 同一次采集的两种视图共享边与返回栈，颜色只提示比较结果，不推断因果。
        const PAGE: usize = 24;
        let total = items.len();
        let page = env.edge_page.min(total.saturating_sub(1) / PAGE);
        if total > 0 {
            let (root, glyph) = match target {
                Target::Key(key) => (key.clone(), "configure"),
                Target::Process(i) => (
                    format!(
                        "PID {} · {}",
                        data.processes[*i].pid, data.processes[*i].name
                    ),
                    "Terminal",
                ),
            };
            detail = detail.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(caption(if env.table {
                        "关联列表"
                    } else {
                        "关联图"
                    }))
                    .child(
                        self.icon_action(
                            "env-graph",
                            if env.table { "network" } else { "list" },
                            if env.table {
                                "查看关系图"
                            } else {
                                "列表"
                            },
                            false,
                            cx,
                            |a, cx| {
                                let e = &mut a.features.ops.detail.environment;
                                e.table = !e.table;
                                cx.notify()
                            },
                        )
                        .ghost(),
                    ),
            );
            if !env.table {
                detail = detail.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .rounded(px(8.))
                        .h(px(36.))
                        .px(px(10.))
                        .bg(primary_soft())
                        .child(symbol(glyph, 16., tone(0)))
                        .child(cell(root).font_weight(WEIGHT_SEMIBOLD)),
                );
            }
        }
        for (n, (dest, label, verdict)) in
            items.into_iter().enumerate().skip(page * PAGE).take(PAGE)
        {
            let ink = match verdict.as_str() {
                "异值" => tone(2),
                "同值" => tone(1),
                _ => fg_muted(),
            };
            let end = n + 1 == total || (n + 1) % PAGE == 0;
            let glyph = if matches!(dest, Target::Key(_)) {
                "configure"
            } else {
                "Terminal"
            };
            let node = ws::item(("env-edge", n), false)
                .flex_1()
                .h(px(32.))
                .when(!env.table, |s| {
                    s.bg(inset_color()).child(symbol(glyph, 15., ink))
                })
                .child(cell(label).font_family(MONO))
                .child(caption(verdict).text_color(ink))
                .on_click(cx.listener(move |a, _, _, cx| a.select_env(dest.clone(), true, cx)));
            detail = detail.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(40.))
                    .when(!env.table, |s| {
                        s.child(
                            div()
                                .relative()
                                .flex_none()
                                .w(px(34.))
                                .h_full()
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(17.))
                                        .top_0()
                                        .bottom(px(if end { 20. } else { 0. }))
                                        .w(px(1.))
                                        .bg(border()),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(17.))
                                        .top(px(19.))
                                        .w(px(17.))
                                        .h(px(1.))
                                        .bg(border()),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(14.))
                                        .top(px(16.))
                                        .size(px(7.))
                                        .rounded_full()
                                        .bg(ink),
                                ),
                        )
                    })
                    .child(node),
            );
        }
        if total > PAGE {
            detail = detail.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(self.icon_action(
                        "env-prev",
                        "chevron-left",
                        "上一页",
                        false,
                        cx,
                        move |a, cx| {
                            a.features.ops.detail.environment.edge_page = page.saturating_sub(1);
                            cx.notify()
                        },
                    ))
                    .child(caption(format!("{} / {}", page + 1, total.div_ceil(PAGE))))
                    .child(self.icon_action(
                        "env-next",
                        "chevron-right",
                        "下一页",
                        false,
                        cx,
                        move |a, cx| {
                            a.features.ops.detail.environment.edge_page =
                                (page + 1).min((total - 1) / PAGE);
                            cx.notify()
                        },
                    )),
            );
        }
        detail.into_any_element()
    }
    fn env_row(&self, target: &Target, cx: &mut Context<Self>) -> AnyElement {
        let env = &self.features.ops.detail.environment;
        let data = &env.data;
        let (name, source, count) = match target {
            Target::Key(key) => {
                let index = &data.index[key];
                let source = match index.definitions.as_slice() {
                    [] => "仅进程".into(),
                    [i] => {
                        let source = &data.entries[*i].source;
                        source
                            .strip_prefix("/etc/systemd/system/")
                            .unwrap_or(source)
                            .to_owned()
                    }
                    other => format!("{} 条记录", other.len()),
                };
                (
                    key.clone(),
                    source,
                    if data.scanned {
                        index.processes.len().to_string()
                    } else {
                        "—".into()
                    },
                )
            }
            Target::Process(i) => {
                let p = &data.processes[*i];
                let location = p.location();
                (
                    format!("{}  {}", p.pid, p.name),
                    if location.is_empty() {
                        p.user.clone()
                    } else {
                        format!("{} · {location}", p.user)
                    },
                    p.links
                        .as_ref()
                        .map_or_else(|| "无权限".into(), |v| v.len().to_string()),
                )
            }
        };
        let dest = target.clone();
        ws::item(
            format!("env-row-{name}"),
            env.selected.as_ref() == Some(target),
        )
        .h(px(34.))
        .w_full()
        .child(cell(name).font_family(MONO))
        .child(cell(source).text_color(fg_muted()))
        .child(caption(count).w(px(56.)).text_right())
        .on_click(cx.listener(move |a, _, _, cx| a.select_env(dest.clone(), false, cx)))
        .into_any_element()
    }

    pub(super) fn environment_view(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let env = &self.features.ops.detail.environment;
        let d = &env.data;
        let query = self.features.forms.env_search.trim().to_lowercase();
        let mut targets = Vec::new();
        if env.processes {
            for (i, p) in d.processes.iter().enumerate() {
                if p.matches_query(&query) {
                    targets.push(Target::Process(i));
                }
            }
        } else {
            for (key, idx) in &d.index {
                // 来源也参与搜索，便于按服务名称或启动文件定位，值不进入搜索索引。
                if !key.to_lowercase().contains(&query)
                    && !idx
                        .definitions
                        .iter()
                        .any(|&i| d.entries[i].source.to_lowercase().contains(&query))
                {
                    continue;
                }
                let defined = idx.definitions.iter().any(|&i| d.entries[i].line > 0);
                if match env.filter {
                    1 => defined,
                    2 => !idx.processes.is_empty(),
                    3 => idx.definitions.len() > 1,
                    _ => true,
                } {
                    targets.push(Target::Key(key.clone()));
                }
            }
        }
        let busy = env.running.is_some();
        let count = targets.len();
        // 图文按钮保持可读宽度，缩小窗口时把搜索框移到第二行。
        let width = window.viewport_size().width.as_f32()
            - self.rail_width(window);
        let mut search_row = None;
        let mut bar = ws::sessions().h(px(48.));
        if matches!(env.panel, Panel::Browse) {
            for (i, label) in ["变量", "进程"].into_iter().enumerate() {
                bar = bar.child(self.icon_action(
                    ("env-mode", i),
                    if i == 0 { "braces" } else { "cpu" },
                    label,
                    env.processes == (i == 1),
                    cx,
                    move |a, cx| {
                        let e = &mut a.features.ops.detail.environment;
                        e.processes = i == 1;
                        e.selected = None;
                        e.history.clear();
                        e.hide_values();
                        a.features.forms.env_search.clear();
                        cx.notify()
                    },
                ));
            }
            let search = div().flex_1().min_w_0().child(self.input_box(
                InputId::EnvSearch,
                if env.processes {
                    "PID、进程、账户、服务或容器"
                } else {
                    "搜索变量名、文件或服务"
                },
                cx,
            ));
            if width < 940. {
                search_row = Some(ws::sessions().h(px(40.)).child(search));
            } else {
                bar = bar.child(search.max_w(px(320.)).min_w(px(200.)));
            }
            bar = bar.child(div().flex_1());
            if busy {
                bar = bar.child(self.icon_action(
                    "env-stop",
                    "circle-stop",
                    "取消扫描",
                    false,
                    cx,
                    |a, _| {
                        if let Some(stop) = &a.features.ops.detail.environment.running {
                            stop.store(true, Ordering::Relaxed);
                        }
                    },
                ));
            } else {
                bar = bar.child(self.env_actions(cx));
            }
        } else {
            bar = bar.child(cell("环境变量  /  配置变更").font_weight(WEIGHT_SEMIBOLD));
        }
        let mut list = div().flex().flex_col().flex_1().min_w_0().min_h_0();
        if !env.processes && matches!(env.panel, Panel::Browse) {
            let mut filters = div()
                .flex()
                .items_center()
                .flex_none()
                .h(px(38.))
                .px(px(8.))
                .gap(px(4.));
            for (i, label) in ["全部", "已配置", "有关联", "多来源"]
                .into_iter()
                .enumerate()
            {
                filters = filters.child(
                    self.icon_action(
                        ("env-filter", i),
                        ["list", "file-cog", "link", "layers"][i],
                        label,
                        false,
                        cx,
                        move |a, cx| {
                            a.features.ops.detail.environment.filter = i;
                            cx.notify()
                        },
                    )
                    .ghost()
                    .when(env.filter == i, |b| b.bg(primary_soft())),
                );
            }
            list = list.child(filters);
        }
        list = list.child(
            div()
                .flex()
                .items_center()
                .flex_none()
                .h(px(32.))
                .px(px(10.))
                .gap(px(9.))
                .bg(inset_color())
                .child(cell(if env.processes {
                    "PID / 进程"
                } else {
                    "变量名"
                }))
                .child(cell(if env.processes {
                    "账户 / 服务 / 容器"
                } else {
                    "来源"
                }))
                .child(
                    caption(if env.processes {
                        "变量数"
                    } else {
                        "PID 数"
                    })
                    .w(px(56.))
                    .text_right(),
                ),
        );
        if count > 0 {
            list = list.child(
                uniform_list(
                    if env.processes {
                        "env-processes"
                    } else {
                        "env-keys"
                    },
                    count,
                    cx.processor(move |a, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|i| targets.get(i))
                            .map(|t| a.env_row(t, cx))
                            .collect()
                    }),
                )
                .w_full()
                .flex_1()
                .min_h_0(),
            );
        } else {
            list = list.child(div().flex_1().flex().items_center().justify_center().child(
                caption(if busy {
                    "正在采集…"
                } else if env.processes && !d.scanned {
                    "点击「扫描进程」查看可读的启动环境"
                } else if env.time.is_empty() {
                    "暂无快照，请检查连接后刷新"
                } else {
                    "当前条件下没有记录"
                }),
            ));
        }
        let mut body = div().flex().flex_1().min_h_0().min_w_0();
        let side = match &env.panel {
            Panel::Browse => env.selected.as_ref().map(|t| self.env_details(t, cx)),
            Panel::Edit(edit) => Some(self.env_editor(edit, cx)),
            Panel::Review => Some(self.env_review(cx)),
            Panel::History => Some(self.env_history(cx)),
            Panel::Restart(service) => Some(self.env_restart(service, cx)),
        };
        let wide = width >= 960.;
        if wide || side.is_none() {
            body = body.child(list);
        }
        if let Some(side) = side {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .min_h_0()
                    .border_l_1()
                    .border_color(border_soft())
                    .when(wide, |s| {
                        s.flex_none().w(px(if matches!(env.panel, Panel::Browse) {
                            380.
                        } else {
                            448.
                        }))
                    })
                    .when(!wide, |s| s.flex_1())
                    .child(side),
            );
        }
        let denied = d.processes.iter().filter(|p| p.links.is_none()).count();
        let stats = if d.scanned {
            format!(
                "可读 {} · 无权限 {} · 跳过 {}",
                d.processes.len() - denied,
                denied,
                d.skipped
            )
        } else {
            "进程未扫描".into()
        };
        ws::document()
            .child(bar)
            .children(search_row)
            .when(!env.status.is_empty(), |s| {
                s.child(
                    div()
                        .px(px(12.))
                        .py(px(6.))
                        .text_size(px(13.))
                        .text_color(tone(0))
                        .child(env.status.clone()),
                )
            })
            .child(body)
            .child(
                ws::sessions()
                    .h(px(30.))
                    .child(caption(format!("{count} 项  ·  {stats}")))
                    .child(div().flex_1())
                    .child(caption(format!(
                        "{}  {}  ·  携带不代表实际读取",
                        d.host, env.time
                    ))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{BTreeMap, Process, Snapshot};

    #[test]
    fn process_search_uses_observed_service_container_and_pid_mapping() {
        let p: Process = serde_json::from_value(serde_json::json!({
            "pid":2468,"start":"100","name":"app","user":"test","links":null,
            "context":{"service":"api.service","container":"Docker aabbccddeeff","pids":[2468,37,1]}
        }))
        .unwrap();
        for query in ["api.service", "docker", "aabbcc", "37"] {
            assert!(p.matches_query(query));
        }
        assert!(!p.matches_query("kubepods"));
    }
    #[test]
    fn reverse_index_keeps_process_only_keys_and_ignores_denied() {
        // 一个进程包含多个变量，另一个进程无权读取，不能把后者算成匹配。
        let mut data = Snapshot::default();
        for (n, links) in [
            Some(BTreeMap::from([
                ("LANG".into(), "同值".into()),
                ("ONLY".into(), "未比较".into()),
            ])),
            None,
        ]
        .into_iter()
        .enumerate()
        {
            data.processes.push(Process {
                pid: n as u32,
                start: "1".into(),
                name: "demo".into(),
                user: "test".into(),
                links,
                context: Default::default(),
                usage: Default::default(),
            });
        }
        data.rebuild();
        assert_eq!(data.index["ONLY"].processes, vec![0]);
        assert_eq!(data.index["LANG"].processes, vec![0]);
    }
}

impl GxboardApp {
    pub(in crate::app) fn show_host_variable(&mut self, name: &str, cx: &mut Context<Self>) {
        let env = &mut self.features.ops.detail.environment;
        if !matches!(env.panel, Panel::Browse) {
            self.set_toast("请先完成主机环境页的当前操作", cx);
            return;
        }
        env.processes = false;
        env.filter = 0;
        env.selected = None;
        env.history.clear();
        env.hide_values();
        self.features.forms.env_search = name.into();
        self.select_ops_app(ENV, cx);
    }
}
