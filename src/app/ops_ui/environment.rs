//! Linux 环境工作区。采集结果只在当前主机内存中存在，变量和进程共用同一份快照。
use super::*;
use gpui_component::button::ButtonVariants;
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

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
}
#[derive(Default, Deserialize)]
struct Snapshot {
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
    review: bool,
    revision: String,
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
    edit: Option<Edit>,
    undo: Option<Edit>,
    revealed: bool,
    // 延时遮罩绑定当次查看，旧计时器不能提前收起下一次查看。
    reveal_id: Option<Arc<()>>,
    edge_page: usize,
    table: bool,
    filter: usize,
}
impl Environment {
    // 离开页面立即恢复掩码。
    pub(super) fn hide_values(&mut self) {
        self.revealed = false;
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
    pub(super) fn reset_environment(&mut self) {
        self.features.ops.detail.environment = Default::default();
        let f = &mut self.features.forms;
        f.env_key.clear();
        f.env_value.clear();
        f.env_search.clear();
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
            self.collect_env(false, None, cx);
        }
    }

    // 每个请求独占取消标识。切换主机或旧请求晚到时，不能覆盖新的快照和编辑草稿。
    fn collect_env(&mut self, scan: bool, edit: Option<Edit>, cx: &mut Context<Self>) {
        let ops = &mut self.features.ops;
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| {
                Some(&p.id) == ops.selected_ssh.as_ref()
                    && ops.detail.sessions.contains(&p.id)
                    && (p.is_local_config() || matches!(p.kind.as_str(), "" | "ssh"))
            })
            .cloned()
        else {
            return;
        };
        let env = &mut ops.detail.environment;
        if env.running.is_some() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        env.running = Some(stop.clone());
        env.attempted = true;
        env.revealed = false;
        env.status = if edit.is_some() {
            "正在保存并核对配置…"
        } else if scan {
            "正在扫描可见进程…"
        } else {
            "正在读取 SSH 环境… "
        }
        .into();
        let request = match &edit {
            Some(e) => {
                json!({"scan":false,"source":e.source,"key":e.key,"value":e.after,"existing":e.before.is_some(),"revision":e.revision})
            }
            None => json!({"scan":scan}),
        };
        let worker = stop.clone();
        let task = cx.background_spawn(async move {
            let raw = crate::remote::environment(&profile, request, &worker)?;
            let mut data: Snapshot = serde_json::from_str(&raw).map_err(|_| {
                serde_json::from_str::<serde_json::Value>(&raw)
                    .ok()
                    .and_then(|v| v["error"].as_str().map(str::to_owned))
                    .unwrap_or_else(|| "采集结果不完整，请检查远端 Python 和登录输出".into())
            })?;
            data.rebuild();
            Ok::<_, String>(data)
        });
        cx.spawn(async move |owner, cx| {
            let result = task.await;
            let _ = owner.update(cx, |a, cx| {
                let env = &mut a.features.ops.detail.environment;
                if !env.running.as_ref().is_some_and(|x| Arc::ptr_eq(x, &stop)) {
                    return;
                }
                env.running = None;
                if stop.load(Ordering::Relaxed) {
                    env.status = "扫描已取消，保留上次结果".into();
                    cx.notify();
                    return;
                }
                match result {
                    Err(e) => {
                        env.status = if edit.is_some() {
                            format!("{e} · 请刷新确认写入结果")
                        } else {
                            e
                        };
                    }
                    Ok(data) => {
                        env.history.clear();
                        env.selected = None;
                        env.revealed = false;
                        env.time = chrono::Local::now().format("%H:%M:%S").to_string();
                        env.status = data.warnings.join(" · ");
                        if let Some(e) = edit {
                            // 回退也走同样的版本检查。只在当前主机内保留最近一次逆操作。
                            let actual = data
                                .entries
                                .iter()
                                .find(|d| d.source == e.source && d.key == e.key);
                            let matched = match &e.after {
                                Some(v) => actual.is_some_and(|d| d.value.as_ref() == Some(v)),
                                None => actual.is_none(),
                            };
                            env.undo =
                                data.files
                                    .get(&e.source)
                                    .filter(|_| matched)
                                    .map(|rev| Edit {
                                        source: e.source.clone(),
                                        key: e.key.clone(),
                                        before: e.after,
                                        after: e.before,
                                        review: true,
                                        revision: rev.clone(),
                                    });
                            env.edit = None;
                            a.features.forms.env_value.clear();
                            a.features.forms.env_key.clear();
                            env.processes = false;
                            env.status = if matched && data.files.contains_key(&e.source) {
                                format!("{} 已保存 · 新会话验证，运行中进程未更新", e.key)
                            } else {
                                "写入结果待核对，请刷新配置".into()
                            };
                        }
                        env.data = data;
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }

    fn select_env(&mut self, target: Target, follow: bool, cx: &mut Context<Self>) {
        let env = &mut self.features.ops.detail.environment;
        if env.edit.is_some() || env.running.is_some() {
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
        env.revealed = false;
        cx.notify()
    }

    fn begin_env_edit(
        &mut self,
        source: String,
        entry: Option<usize>,
        delete: bool,
        cx: &mut Context<Self>,
    ) {
        let env = &mut self.features.ops.detail.environment;
        if env.running.is_some() {
            return;
        }
        let Some(revision) = env.data.files.get(&source).cloned() else {
            return;
        };
        let old = entry.and_then(|i| env.data.entries.get(i));
        let key = old.map(|e| e.key.clone()).unwrap_or_default();
        let before = old.and_then(|e| e.value.clone());
        self.features.forms.env_key = key.clone();
        self.features.forms.env_value = before.clone().unwrap_or_default();
        env.edit = Some(Edit {
            source,
            key,
            before,
            after: if delete {
                None
            } else {
                Some(self.features.forms.env_value.clone())
            },
            review: delete,
            revision,
        });
        env.revealed = false;
        cx.notify()
    }

    fn preview_env(&mut self, cx: &mut Context<Self>) {
        let forms = &self.features.forms;
        let env = &mut self.features.ops.detail.environment;
        let Some(edit) = env.edit.as_mut() else {
            return;
        };
        // 对已有项只允许改值，禁止输入法的延迟事件把编辑变成意外重命名。
        let key = if edit.before.is_some() {
            edit.key.as_str()
        } else {
            forms.env_key.trim()
        };
        let val = &forms.env_value;
        if key.is_empty()
            || key.len() > 255
            || key.starts_with(|c: char| c.is_ascii_digit())
            || !key.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric())
        {
            self.set_toast("变量名应由字母、数字和下划线组成，不能以数字开头", cx);
            return;
        }
        // 保持与远端的保护项规则一致；敏感项不能进入明文差异预览。
        if regex::Regex::new("(?i)pass|secret|token|key|auth|cookie|credential|session|jwt|signing|proxy|dsn|connection_string|url|uri|cert|private|access").unwrap().is_match(key)
            || val.contains("PRIVATE KEY") || val.to_ascii_lowercase().contains("bearer ") || (val.contains("://") && val.contains('@')) {
            self.set_toast("敏感项不支持明文编辑，请使用专用凭据管理",cx);return;
        }
        if edit.before.is_none()
            && env
                .data
                .entries
                .iter()
                .any(|d| d.key == key && d.source == edit.source)
        {
            self.set_toast("该来源已定义同名变量，请从详情编辑", cx);
            return;
        }
        if val.len() > 4096 || val.contains('\'') || val.chars().any(char::is_control) {
            self.set_toast("请输入不含单引号与控制字符的单行值，最多 4096 字节", cx);
            return;
        }
        if edit.before.is_none() {
            edit.key = forms.env_key.trim().into();
        }
        edit.after = Some(val.clone());
        edit.review = true;
        cx.notify()
    }

    fn env_editor(&self, edit: &Edit, cx: &mut Context<Self>) -> AnyElement {
        let env = &self.features.ops.detail.environment;
        let deleting = edit.after.is_none();
        let mut form = div()
            .id("environment-editor")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(16.))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child(if deleting {
                        "删除定义"
                    } else if edit.review {
                        "预览更改"
                    } else if edit.before.is_none() {
                        "新增变量"
                    } else {
                        "编辑变量"
                    }),
            )
            .child(
                caption(format!(
                    "{} · UID {} · {}",
                    env.data.host, env.data.user, edit.source
                ))
                .my(px(10.)),
            );
        if edit.review {
            form = form.child(div().font_family(MONO).child(edit.key.clone()));
            for (prefix, value, color) in [
                ("−", &edit.before, danger_text()),
                ("+", &edit.after, success_color()),
            ] {
                if let Some(v) = value {
                    form = form.child(
                        div()
                            .bg(inset_color())
                            .my(px(4.))
                            .p(px(9.))
                            .rounded(px(6.))
                            .text_color(color)
                            .font_family(MONO)
                            .child(format!("{prefix} {}", display(v))),
                    );
                }
            }
            let count = env
                .data
                .index
                .get(&edit.key)
                .map_or(0, |v| v.processes.len());
            form = form.child(caption(if env.data.scanned {
                format!("{count} 个 PID 启动时携带同名变量，不能据此确认依赖。")
            } else {
                "尚未扫描进程".into()
            }));
        } else {
            if edit.before.is_none() {
                for (n, src) in env.data.files.keys().enumerate() {
                    let src = src.clone();
                    form = form.child(self.icon_action(
                        ("env-source", n),
                        "file-text",
                        src.clone(),
                        src == edit.source,
                        cx,
                        move |a, cx| {
                            if let Some(e) = &mut a.features.ops.detail.environment.edit {
                                e.source = src.clone();
                            }
                            cx.notify()
                        },
                    ));
                }
                form = form
                    .child(caption("变量名").mt(px(10.)))
                    .child(self.input_box(InputId::EnvKey, "例如 JAVA_HOME", cx));
            } else {
                form = form.child(div().font_family(MONO).child(edit.key.clone()));
            }
            form = form
                .child(caption("值 · 仅支持非敏感字面量").mt(px(10.)))
                .child(self.input_box(InputId::EnvValue, "留空表示空字符串", cx));
            if self.features.forms.env_key.ends_with("PATH") {
                // 按索引交换路径段，保留重复路径和空段的实际含义。
                let parts = self.features.forms.env_value.split(':').collect::<Vec<_>>();
                for (i, part) in parts.iter().enumerate() {
                    let mut row = div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .mt(px(4.))
                        .child(cell(format!(
                            "{}   {}",
                            i + 1,
                            if part.is_empty() {
                                "空路径段"
                            } else {
                                part
                            }
                        )));
                    for (delta, icon, title) in
                        [(-1, "arrow-up", "上移"), (1, "arrow-down", "下移")]
                    {
                        if let Some(j) = i.checked_add_signed(delta).filter(|j| *j < parts.len()) {
                            row = row.child(crate::ui::mini((icon, i), icon, title).on_click(
                                cx.listener(move |a, _, _, cx| {
                                    let value = &mut a.features.forms.env_value;
                                    let mut parts = value.split(':').collect::<Vec<_>>();
                                    if i < parts.len() && j < parts.len() {
                                        parts.swap(i, j);
                                        *value = parts.join(":");
                                        cx.notify()
                                    }
                                }),
                            ));
                        }
                    }
                    form = form.child(row);
                }
            }
        }
        form = form.child(
            caption("只修改所选文件。请在新登录或新交互会话验证，已有进程不会自动更新。")
                .my(px(12.)),
        );
        if env.running.is_none() {
            form = form.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        self.icon_action("env-cancel", "x", "取消", false, cx, |a, cx| {
                            a.features.ops.detail.environment.edit = None;
                            a.features.forms.env_value.clear();
                            a.features.forms.env_key.clear();
                            cx.notify()
                        }),
                    )
                    .child(self.icon_action(
                        "env-apply",
                        if deleting {
                            "trash"
                        } else if edit.review {
                            "save"
                        } else {
                            "file-diff"
                        },
                        if deleting {
                            "确认删除"
                        } else if edit.review {
                            "确认保存"
                        } else {
                            "预览更改"
                        },
                        true,
                        cx,
                        |a, cx| {
                            let Some(e) = a.features.ops.detail.environment.edit.clone() else {
                                return;
                            };
                            if e.review {
                                a.collect_env(false, Some(e), cx)
                            } else {
                                a.preview_env(cx)
                            }
                        },
                    )),
            );
        }
        form.into_any_element()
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
                            e.revealed = false;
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
                if links
                    .definitions
                    .iter()
                    .any(|&i| data.entries[i].value.is_some())
                {
                    detail = detail.child(
                        self.icon_action(
                            "env-show",
                            if env.revealed { "eye-off" } else { "eye" },
                            if env.revealed {
                                "隐藏值"
                            } else {
                                "查看普通值"
                            },
                            false,
                            cx,
                            |a, cx| {
                                let e = &mut a.features.ops.detail.environment;
                                e.revealed = !e.revealed;
                                if e.revealed {
                                    let token = Arc::new(());
                                    e.reveal_id = Some(token.clone());
                                    cx.spawn(async move |owner, cx| {
                                        cx.background_executor()
                                            .timer(std::time::Duration::from_secs(15))
                                            .await;
                                        let _ = owner.update(cx, |a, cx| {
                                            let env = &mut a.features.ops.detail.environment;
                                            if env
                                                .reveal_id
                                                .as_ref()
                                                .is_some_and(|id| Arc::ptr_eq(id, &token))
                                            {
                                                env.hide_values();
                                                cx.notify();
                                            }
                                        });
                                    })
                                    .detach();
                                }
                                cx.notify()
                            },
                        )
                        .ghost(),
                    );
                }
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
                                Some(v) if env.revealed => display(v),
                                _ => "••••••••".into(),
                            },
                        ));
                    if data.files.contains_key(&src)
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
                        block = block.child(caption("只读"));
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
                    items.push((
                        Target::Process(i),
                        format!("{}  ·  {}", p.pid, p.name),
                        verdict,
                    ));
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
                (
                    format!("{}  {}", p.pid, p.name),
                    p.user.clone(),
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
                if format!("{} {} {}", p.pid, p.name, p.user)
                    .to_lowercase()
                    .contains(&query)
                {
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
        // 图文按钮保持可读宽度，停靠助手或缩小窗口时把搜索框移到第二行。
        let width = window.viewport_size().width.as_f32()
            - self.rail_width(window)
            - self.dock_width(window);
        let mut search_row = None;
        let mut bar = ws::sessions().h(px(48.));
        if env.edit.is_none() {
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
                        e.revealed = false;
                        a.features.forms.env_search.clear();
                        cx.notify()
                    },
                ));
            }
            let search = div().flex_1().min_w_0().child(self.input_box(
                InputId::EnvSearch,
                if env.processes {
                    "PID、进程名或账户"
                } else {
                    "搜索变量名、文件或服务"
                },
                cx,
            ));
            if width < 760. {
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
                bar = bar
                    .child(
                        crate::ui::mini("env-refresh", "refresh-cw", "刷新当前快照").on_click(
                            cx.listener(|a, _, _, cx| {
                                a.collect_env(
                                    a.features.ops.detail.environment.data.scanned,
                                    None,
                                    cx,
                                )
                            }),
                        ),
                    )
                    .child(self.icon_action(
                        "env-scan",
                        "scan-search",
                        if d.scanned {
                            "重新扫描"
                        } else {
                            "扫描进程"
                        },
                        false,
                        cx,
                        |a, cx| a.collect_env(true, None, cx),
                    ));
                if env.undo.is_some() {
                    bar = bar.child(self.icon_action(
                        "env-undo",
                        "rotate-ccw",
                        "回退",
                        false,
                        cx,
                        |a, cx| {
                            let e = &mut a.features.ops.detail.environment;
                            e.edit = e.undo.clone();
                            cx.notify()
                        },
                    ));
                }
                if !env.processes {
                    bar = bar.child(self.icon_action(
                        "env-add",
                        "plus",
                        "新增变量",
                        true,
                        cx,
                        |a, cx| {
                            let files = &a.features.ops.detail.environment.data.files;
                            if let Some(source) = [
                                "~/.profile",
                                "~/.bashrc",
                                "~/.bash_profile",
                                "/etc/environment",
                            ]
                            .into_iter()
                            .find(|s| files.contains_key(*s))
                            {
                                a.begin_env_edit(source.into(), None, false, cx)
                            } else {
                                a.set_toast("未找到可安全写入的现有配置文件", cx)
                            }
                        },
                    ));
                }
            }
        } else {
            bar = bar.child(cell("环境变量  /  配置变更").font_weight(WEIGHT_SEMIBOLD));
        }
        let mut list = div().flex().flex_col().flex_1().min_w_0().min_h_0();
        if !env.processes && env.edit.is_none() {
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
                .child(cell(if env.processes { "账户" } else { "来源" }))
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
        let side = env
            .edit
            .as_ref()
            .map(|e| self.env_editor(e, cx))
            .or_else(|| env.selected.as_ref().map(|t| self.env_details(t, cx)));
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
                    .when(wide, |s| s.flex_none().w(px(380.)))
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
            });
        }
        data.rebuild();
        assert_eq!(data.index["ONLY"].processes, vec![0]);
        assert_eq!(data.index["LANG"].processes, vec![0]);
    }
}
