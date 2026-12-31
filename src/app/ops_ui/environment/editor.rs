use super::jobs::unit_name;
use super::*;

fn section(id: &'static str, title: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(14.))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(WEIGHT_SEMIBOLD)
                .mb(px(8.))
                .child(title),
        )
}

fn line() -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .my(px(6.))
}

fn validate(key: &str, value: &str, source: &str) -> Result<(), &'static str> {
    if key.is_empty()
        || key.len() > 255
        || key.starts_with(|c: char| c.is_ascii_digit())
        || !key.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric())
    {
        return Err("名称限 255 位字母、数字和下划线，不能以数字开头");
    }
    static PRIVATE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new("(?i)pass|secret|token|key|auth|cookie|credential|session|jwt|signing|proxy|dsn|connection_string|url|uri|cert|private|access").unwrap()
    });
    if PRIVATE.is_match(key)
        || value.contains("PRIVATE KEY")
        || value.to_ascii_lowercase().contains("bearer ")
        || (value.contains("://") && value.contains('@'))
    {
        return Err("敏感项不能写入环境配置，请使用专用凭据管理");
    }
    if value.len() > 4096
        || value.chars().any(char::is_control)
        || value.contains(['\'', '\u{2028}', '\u{2029}'])
    {
        return Err("请输入不含单引号或控制字符的单行值，最多 4096 字节");
    }
    if unit_name(source).is_some() && value.contains(['\\', '%', '"']) {
        return Err("受管配置不接受双引号、反斜杠和百分号");
    }
    if source == "/etc/environment"
        && !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_./:@%+=,-".contains(&b))
    {
        return Err("系统登录环境不支持空格或特殊字符");
    }
    Ok(())
}

impl Environment {
    fn open_panel(&mut self, panel: Panel) {
        self.panel = panel;
        self.discard_edit = false;
        self.hide_values();
    }

    fn stage(&mut self, edit: Edit) -> Result<(), &'static str> {
        if self.queue.len() >= 32 {
            return Err("每批最多 32 项，请先确认已有更改");
        }
        if self
            .queue
            .iter()
            .any(|e| e.source == edit.source && e.key == edit.key)
        {
            return Err("该文件的同名变量已在待提交列表中，请先移除原计划");
        }
        if self.data.files.get(&edit.source) != Some(&edit.revision) || self.stale {
            return Err("目标文件已变化，请先重新读取");
        }
        if edit.before.is_none()
            && self
                .data
                .entries
                .iter()
                .any(|e| e.source == edit.source && e.key == edit.key)
        {
            return Err("目标文件已有同名变量，请从变量详情编辑");
        }
        if edit.before == edit.after {
            return Err("内容未发生变化");
        }
        self.queue.push(edit);
        self.queue.sort_by(|a, b| a.source.cmp(&b.source));
        self.open_panel(Panel::Review);
        self.status.clear();
        Ok(())
    }
}

impl GxboardApp {
    pub(super) fn env_actions(&self, cx: &mut Context<Self>) -> Div {
        let env = &self.features.ops.detail.environment;
        let mut actions = div().flex().items_center().gap(px(6.));
        if env.queue.is_empty() {
            actions = actions
                .child(
                    crate::ui::mini("env-refresh", "refresh-cw", "重新读取当前快照").on_click(
                        cx.listener(|a, _, _, cx| {
                            a.collect_env(
                                Job::Read(a.features.ops.detail.environment.data.scanned),
                                cx,
                            )
                        }),
                    ),
                )
                .child(self.icon_action(
                    "env-scan",
                    "scan-search",
                    if env.data.scanned {
                        "重新扫描"
                    } else {
                        "扫描进程"
                    },
                    false,
                    cx,
                    |a, cx| a.collect_env(Job::Read(true), cx),
                ))
                .child(
                    crate::ui::mini("env-history", "history", "变更记录与服务验证").on_click(
                        cx.listener(|a, _, _, cx| {
                            a.features.ops.detail.environment.open_panel(Panel::History);
                            cx.notify();
                        }),
                    ),
                );
            if !env.undo.is_empty() && !env.stale {
                actions = actions.child(
                    crate::ui::mini("env-undo", "rotate-ccw", "预览最近一次回退").on_click(
                        cx.listener(|a, _, _, cx| {
                            let env = &mut a.features.ops.detail.environment;
                            env.queue = env.undo.clone();
                            env.open_panel(Panel::Review);
                            cx.notify();
                        }),
                    ),
                );
            }
        } else {
            actions = actions.child(self.icon_action(
                "env-queue",
                "file-diff",
                format!("待提交 {}", env.queue.len()),
                false,
                cx,
                |a, cx| {
                    a.features.ops.detail.environment.open_panel(Panel::Review);
                    cx.notify();
                },
            ));
        }
        if !env.processes {
            actions = actions.child(
                self.icon_action("env-add", "plus", "新增变量", true, cx, |a, cx| {
                    a.begin_env_edit(String::new(), None, false, cx)
                })
                .disabled(env.stale || env.queue.len() >= 32),
            );
        }
        actions
    }

    pub(super) fn env_eye(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let open = self.features.ops.detail.environment.preview_value == Some(index);
        crate::ui::mini(
            ("env-reveal", index),
            if open { "eye-off" } else { "eye" },
            if open {
                "隐藏普通值"
            } else {
                "仅查看此项 15 秒"
            },
        )
        .on_click(cx.listener(move |a, _, _, cx| {
            let env = &mut a.features.ops.detail.environment;
            env.preview_value = (!open).then_some(index);
            if !open {
                let token = Arc::new(());
                env.reveal_id = Some(token.clone());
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
            cx.notify();
        }))
        .into_any_element()
    }

    pub(super) fn begin_env_edit(
        &mut self,
        source: String,
        entry: Option<usize>,
        delete: bool,
        cx: &mut Context<Self>,
    ) {
        let env = &mut self.features.ops.detail.environment;
        if env.running.is_some() || env.stale || !matches!(env.panel, Panel::Browse) {
            return;
        }
        if env.data.files.is_empty() {
            env.status = "当前账户没有可安全写入的配置来源，不会自动提权".into();
            cx.notify();
            return;
        }
        let mut edit = Edit {
            source,
            key: String::new(),
            before: None,
            after: None,
            revision: String::new(),
        };
        if let Some(index) = entry {
            let Some(d) = env
                .data
                .entries
                .get(index)
                .filter(|d| d.source == edit.source && d.value.is_some())
            else {
                return;
            };
            let Some(revision) = env.data.files.get(&edit.source) else {
                return;
            };
            edit.key = d.key.clone();
            edit.before = d.value.clone();
            edit.revision = revision.clone();
        }
        if delete {
            if let Err(error) = env.stage(edit) {
                env.status = error.into();
            }
        } else {
            self.features.forms.env_source_search.clear();
            self.features.forms.env_key = edit.key.clone();
            self.features.forms.env_value = edit.before.clone().unwrap_or_default();
            env.open_panel(Panel::Edit(edit));
            env.status.clear();
        }
        cx.notify()
    }

    fn preview_env(&mut self, cx: &mut Context<Self>) {
        let env = &mut self.features.ops.detail.environment;
        let Panel::Edit(mut edit) = env.panel.clone() else {
            return;
        };
        let forms = &mut self.features.forms;
        if !forms.env_source_search.trim().is_empty() {
            env.status = "请先选择筛选后的写入目标".into();
            cx.notify();
            return;
        }
        if edit.before.is_none() {
            edit.key = forms.env_key.trim().into();
        }
        let result = validate(&edit.key, &forms.env_value, &edit.source).and_then(|_| {
            edit.after = Some(forms.env_value.clone());
            env.stage(edit)
        });
        match result {
            Err(e) => env.status = e.into(),
            Ok(()) => {
                forms.env_key.clear();
                forms.env_value.clear();
            }
        }
        cx.notify();
    }

    fn env_sources(&self, current: &str, cx: &mut Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        let query = self.features.forms.env_source_search.trim().to_lowercase();
        let mut choices: Vec<_> = self
            .features
            .ops
            .detail
            .environment
            .data
            .files
            .keys()
            .filter(|path| {
                unit_name(path)
                    .unwrap_or(path)
                    .to_lowercase()
                    .contains(&query)
            })
            .cloned()
            .collect();
        if choices.is_empty() {
            return caption("没有匹配的写入目标").into_any_element();
        }
        choices.sort_by_key(|s| unit_name(s).is_some());
        let selected = current.to_owned();
        let label = if !query.is_empty() {
            "请选择筛选后的目标"
        } else if current.is_empty() {
            "请选择账户文件或服务"
        } else {
            unit_name(current).unwrap_or(current)
        };
        crate::ui::form::select("env-source", label.to_owned())
            .w_full()
            .dropdown_menu(move |m, _, _| {
                let mut menu = m
                    .accessibility_label("写入目标")
                    .scrollable(true)
                    .max_h(px(340.))
                    .min_w(px(260.));
                for path in &choices {
                    let id = path.clone();
                    let app = owner.clone();
                    let unit = unit_name(path);
                    let label = unit.unwrap_or(path).to_owned();
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .icon(crate::app::menus::icon(if unit.is_some() {
                                "server"
                            } else {
                                "file-text"
                            }))
                            .checked(path == &selected)
                            .on_click(move |_, _, cx| {
                                let _ = app.update(cx, |a, cx| {
                                    let env = &mut a.features.ops.detail.environment;
                                    if let Panel::Edit(e) = &mut env.panel
                                        && e.before.is_none()
                                        && let Some(rev) = env.data.files.get(&id)
                                    {
                                        e.source = id.clone();
                                        e.revision = rev.clone();
                                        a.features.forms.env_source_search.clear();
                                        env.status.clear();
                                        cx.notify();
                                    }
                                });
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    fn discard_env_edit(&mut self, cx: &mut Context<Self>) {
        let env = &mut self.features.ops.detail.environment;
        let Panel::Edit(edit) = &env.panel else {
            return;
        };
        let f = &mut self.features.forms;
        if !env.discard_edit
            && (f.env_key != edit.key || f.env_value != edit.before.as_deref().unwrap_or_default())
        {
            env.discard_edit = true;
            env.hide_values();
        } else {
            f.env_value.clear();
            f.env_key.clear();
            f.env_source_search.clear();
            env.open_panel(Panel::Browse);
            env.status.clear();
        }
        cx.notify();
    }

    pub(super) fn env_editor(&self, edit: &Edit, cx: &mut Context<Self>) -> AnyElement {
        let env = &self.features.ops.detail.environment;
        let add = edit.before.is_none();
        let mut form = section("env-editor", if add { "新增变量" } else { "编辑变量" })
            .child(caption(format!("{} · UID {}", env.data.host, env.data.user)).mb(px(8.)));
        if add {
            form = form
                .when(env.data.files.len() > 8, |s| {
                    s.child(self.input_box(
                        InputId::EnvSourceSearch,
                        "筛选账户配置文件或服务名",
                        cx,
                    ))
                })
                .child(self.env_sources(&edit.source, cx))
                .child(caption("变量名").mt(px(9.)))
                .child(self.input_box(InputId::EnvKey, "例如 JAVA_HOME", cx));
        } else {
            form = form.child(div().font_family(MONO).child(edit.key.clone()));
        }
        let input = &self.features.forms;
        let key = if add { input.env_key.trim() } else { &edit.key };
        let valid = validate(key, &input.env_value, &edit.source);
        form = form
            .child(caption(edit.source.clone()).mt(px(8.)))
            .child(
                line()
                    .child(cell("值 · 留空将设置空字符串"))
                    .when(valid.is_ok(), |s| s.child(self.env_eye(usize::MAX, cx))),
            )
            .child(self.input_box(InputId::EnvValue, "仅限非敏感单行字面量", cx));
        if let Err(error) = valid {
            if !key.is_empty() {
                form = form.child(caption(error).mt(px(6.)));
            }
        } else if env.preview_value == Some(usize::MAX) {
            form = form.child(div().font_family(MONO).child(display(&input.env_value)));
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

        let note = if unit_name(&edit.source).is_some() {
            "只写受管覆盖文件，原 unit 和 EnvironmentFile 保持不变。保存不会重启服务，密钥请用专用凭据机制。"
        } else if edit.source == "/etc/environment" {
            "系统登录配置可能影响所有后续登录账户。是否加载取决于系统配置。"
        } else {
            "需要相应的新登录或交互会话验证。不会执行启动文件或更改已有进程。"
        };
        if env.discard_edit {
            return form
                .child(caption("此项尚未加入待提交列表，放弃后无法恢复。").my(px(10.)))
                .child(
                    line()
                        .child(self.icon_action(
                            "env-continue",
                            "arrow-left",
                            "继续编辑",
                            true,
                            cx,
                            |a, cx| {
                                a.features.ops.detail.environment.discard_edit = false;
                                cx.notify();
                            },
                        ))
                        .child(
                            self.icon_action(
                                "env-drop",
                                "trash",
                                "放弃更改",
                                false,
                                cx,
                                Self::discard_env_edit,
                            )
                            .danger(),
                        ),
                )
                .into_any_element();
        }
        form.child(caption(note).my(px(10.)))
            .child(
                line()
                    .child(self.icon_action(
                        "env-cancel",
                        "x",
                        "取消",
                        false,
                        cx,
                        Self::discard_env_edit,
                    ))
                    .child(
                        self.icon_action(
                            "env-preview",
                            "file-diff",
                            "预览更改",
                            true,
                            cx,
                            Self::preview_env,
                        )
                        .disabled(
                            edit.source.is_empty()
                                || key.is_empty()
                                || valid.is_err()
                                || !input.env_source_search.trim().is_empty(),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn env_diff(&self, edit: &Edit, index: usize, compare: bool, cx: &mut Context<Self>) -> Div {
        let env = &self.features.ops.detail.environment;
        let revealed = env.preview_value == Some(index);
        let shown = |v: &Option<String>| match v {
            None => "未定义".to_owned(),
            Some(s) if s.is_empty() => "空字符串".to_owned(),
            Some(s) if revealed => display(s),
            _ => "••••••••".into(),
        };
        let action = if edit.after.is_none() {
            "删除"
        } else if edit.before.is_none() {
            "新增"
        } else {
            "修改"
        };
        let mut row = div()
            .my(px(5.))
            .rounded(px(8.))
            .bg(inset_color())
            .p(px(10.))
            .child(
                line()
                    .child(cell(format!("{action}  {}", edit.key)).font_family(MONO))
                    .child(self.env_eye(index, cx))
                    .when(
                        !compare && edit.after.is_some() && env.running.is_none(),
                        |s| {
                            s.child(
                                crate::ui::mini(("env-revise", index), "pencil", "返回编辑此项")
                                    .on_click(cx.listener(move |a, _, _, cx| {
                                        let env = &mut a.features.ops.detail.environment;
                                        if index < env.queue.len() && env.running.is_none() {
                                            let edit = env.queue.remove(index);
                                            let forms = &mut a.features.forms;
                                            forms.env_key = edit.key.clone();
                                            forms.env_value =
                                                edit.after.clone().unwrap_or_default();
                                            forms.env_source_search.clear();
                                            env.open_panel(Panel::Edit(edit));
                                            cx.notify();
                                        }
                                    })),
                            )
                        },
                    )
                    .when(!compare && env.running.is_none(), |s| {
                        s.child(
                            crate::ui::mini(("unstage", index), "x", "从本次更改移除").on_click(
                                cx.listener(move |a, _, _, cx| {
                                    let env = &mut a.features.ops.detail.environment;
                                    if index < env.queue.len() && env.running.is_none() {
                                        env.queue.remove(index);
                                        env.hide_values();
                                        if env.queue.is_empty() {
                                            env.panel = Panel::Browse;
                                        }
                                        cx.notify();
                                    }
                                }),
                            ),
                        )
                    }),
            )
            .child(
                div()
                    .text_color(danger_text())
                    .font_family(MONO)
                    .child(format!("− {}", shown(&edit.before))),
            )
            .child(
                div()
                    .text_color(success_color())
                    .font_family(MONO)
                    .child(format!("+ {}", shown(&edit.after))),
            );
        if compare {
            let actual = env
                .data
                .entries
                .iter()
                .find(|d| d.key == edit.key && d.source == edit.source);
            let value = if env.stale || !env.data.files.contains_key(&edit.source) {
                "待重新读取或不可写".into()
            } else {
                match actual {
                    None => "未定义".into(),
                    Some(d) if d.value.is_none() => "无法解析或受保护".into(),
                    Some(d) => shown(&d.value),
                }
            };
            row = row.child(caption(format!("当前配置 · {value}")));
        } else if env.data.scanned {
            let ids = env
                .data
                .index
                .get(&edit.key)
                .map(|v| v.processes.as_slice())
                .unwrap_or_default();
            let sample = ids
                .iter()
                .take(6)
                .map(|&i| {
                    let p = &env.data.processes[i];
                    let location = p.location();
                    if location.is_empty() {
                        p.pid.to_string()
                    } else {
                        format!("{}（{location}）", p.pid)
                    }
                })
                .collect::<Vec<_>>()
                .join("、");
            row = row.child(caption(if ids.is_empty() {
                "本次可读范围未发现同名 PID".into()
            } else {
                format!("同名 PID 共 {} 个 · {sample}", ids.len())
            }));
        } else {
            row = row.child(caption("进程未扫描"));
        }
        row
    }

    pub(super) fn env_review(&self, cx: &mut Context<Self>) -> AnyElement {
        let env = &self.features.ops.detail.environment;
        let mut form = section("env-confirm", "预览更改").child(caption(format!(
            "{} · UID {} · {} 项 · 按文件提交",
            env.data.host,
            env.data.user,
            env.queue.len()
        )));
        let mut previous = "";
        for (i, e) in env.queue.iter().enumerate() {
            if previous != e.source {
                previous = &e.source;
                form = form.child(
                    div()
                        .mt(px(9.))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .child(e.source.clone()),
                );
                if let Some(unit) = unit_name(&e.source) {
                    form = form.child(caption(format!(
                        "目标服务 {unit} · 仅写覆盖文件，重启另行确认"
                    )));
                } else if e.source == "/etc/environment" {
                    form = form.child(caption("系统级更改，可能影响所有后续登录账户"));
                }
            }
            form = form.child(self.env_diff(e, i, false, cx));
        }
        let destructive = env.queue.iter().any(|e| e.after.is_none());
        if destructive {
            form = form
                .child(caption("删除定义后，其他来源的同名值可能生效。").text_color(danger_text()));
        }
        form = form.child(
            caption("同名不代表实际依赖。各文件独立保存，可能部分成功。已有进程不会更新。")
                .my(px(8.)),
        );
        if env.running.is_none() {
            form = form.child(
                line()
                    .child(self.icon_action(
                        "env-more",
                        "list-plus",
                        "继续添加",
                        false,
                        cx,
                        |a, cx| {
                            let env = &mut a.features.ops.detail.environment;
                            env.selected = None;
                            env.open_panel(Panel::Browse);
                            cx.notify();
                        },
                    ))
                    .child(
                        self.icon_action(
                            "env-apply",
                            "save",
                            if destructive {
                                "确认更改及删除"
                            } else {
                                "确认保存"
                            },
                            true,
                            cx,
                            |a, cx| {
                                let env = &a.features.ops.detail.environment;
                                if matches!(env.panel, Panel::Review) {
                                    a.collect_env(Job::Apply(env.queue.clone()), cx);
                                }
                            },
                        )
                        .when(destructive, |s| s.danger()),
                    ),
            );
        }
        form.into_any_element()
    }

    pub(super) fn env_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let ops = &self.features.ops;
        let env = &ops.detail.environment;
        let mut panel = section("env-log", "变更记录与验证").child(caption(
            "只记录目标、操作和结果，不保存变量值。仅本次连接中最近一次已核对的更改可预览回退。",
        ));
        if env.running.is_none() {
            panel = panel.child(
                line()
                    .child(self.icon_action(
                        "env-return",
                        "arrow-left",
                        "返回变量",
                        false,
                        cx,
                        |a, cx| {
                            a.features.ops.detail.environment.open_panel(Panel::Browse);
                            cx.notify();
                        },
                    ))
                    .child(self.icon_action(
                        "env-reload",
                        "refresh-cw",
                        "重新读取",
                        false,
                        cx,
                        |a, cx| a.collect_env(Job::Read(false), cx),
                    )),
            );
        }
        if !env.failed.is_empty() {
            panel = panel.child(caption("上次未核对成功的更改 · 仅供比较"));
            for (i, e) in env.failed.iter().enumerate() {
                panel = panel
                    .child(caption(e.source.clone()))
                    .child(self.env_diff(e, i, true, cx));
            }
        }
        let mut count = 0usize;
        for record in self
            .env_records()
            .into_iter()
            .filter(|r| Some(&r.profile) == ops.selected_ssh.as_ref())
        {
            count += 1;
            let mut row = div()
                .my(px(5.))
                .rounded(px(8.))
                .bg(inset_color())
                .p(px(10.))
                .child(caption(format!(
                    "{} · {} · UID {}",
                    record.time, record.host, record.uid
                )))
                .child(div().my(px(4.)).child(record.source.clone()))
                .child(caption(record.summary))
                .child(div().mt(px(5.)).text_size(px(13.)).child(record.result));
            if !env.stale
                && env.running.is_none()
                && let Some(service) = env
                    .services
                    .iter()
                    .find(|s| s.record == record.id && s.source == record.source)
                    .cloned()
            {
                row = row.child(self.icon_action(
                    ("env-inspect", count),
                    "activity",
                    "查看重启计划",
                    false,
                    cx,
                    move |a, cx| {
                        a.collect_env(Job::Inspect(service.clone()), cx);
                    },
                ));
            }
            panel = panel.child(row);
        }
        if count == 0 {
            panel = panel.child(caption("此连接暂无变更记录").mt(px(10.)));
        }
        panel.into_any_element()
    }

    pub(super) fn env_restart(&self, service: &Service, cx: &mut Context<Self>) -> AnyElement {
        let env = &self.features.ops.detail.environment;
        let title = unit_name(&service.source).unwrap_or("");
        let mut panel=section("env-restart","确认服务重启")
            .child(caption(format!("{} · UID {}",env.data.host,env.data.user)))
            .child(div().my(px(10.)).font_weight(WEIGHT_SEMIBOLD).child(format!("{title} · PID {}",service.pid)))
            .child(caption(service.source.clone()))
            .child(div().my(px(8.)).child(format!("核对启动环境 · {}",service.keys.join("、"))))
            .child(caption("将重新加载整台主机的 systemd 配置，再尝试重启此运行中的服务。可能影响依赖服务并短暂中断业务。其他已写入但未重载的配置也可能生效。"));
        if env.running.is_none() {
            let plan = service.clone();
            panel = panel.child(
                line()
                    .child(self.icon_action(
                        "env-no-restart",
                        "arrow-left",
                        "暂不重启",
                        false,
                        cx,
                        |a, cx| {
                            a.features.ops.detail.environment.open_panel(Panel::History);
                            cx.notify();
                        },
                    ))
                    .child(
                        self.icon_action(
                            "env-do-restart",
                            "rotate-ccw",
                            "确认重载并重启",
                            false,
                            cx,
                            move |a, cx| {
                                if matches!(
                                    a.features.ops.detail.environment.panel,
                                    Panel::Restart(_)
                                ) {
                                    a.collect_env(Job::Restart(plan.clone()), cx);
                                }
                            },
                        )
                        .danger(),
                    ),
            );
        }
        panel.into_any_element()
    }
}
