use super::*;
use gpui_component::dialog::{Dialog, DialogFooter};
use std::path::PathBuf;
pub(super) fn global() -> Resource {
    Resource::new(0, "global", "", "全局")
}
pub(super) fn path(r: &Resource) -> PathBuf {
    let mut p = PersistentState::store_dir().join("instructions");
    if r.kind != "global" {
        p.push(KEYS[r.page]);
        if !r.id.is_empty() {
            p.push(digest(&format!("{}:{}", r.kind, r.id)))
        }
    }
    p.join("AGENTS.md")
}
pub(super) fn tool_mode(url: &str, body: &mut Value) -> bool {
    let deep = url::Url::parse(url).is_ok_and(|u| u.host_str() == Some("api.deepseek.com"));
    if deep {
        body["thinking"] = json!({"type":"disabled"})
    }
    deep
}

pub(super) fn probe(url: String, key: String, model: String) -> Result<bool, String> {
    let mut failures = vec![];
    let stop = AtomicBool::new(false);
    for stream in [true, false] {
        let mut body = json!({"model":model,"stream":stream,"messages":[{"role":"user","content":"Call capability_check exactly once with {}. Do not output text. After receiving the tool response, reply OK in plain text."}],"tools":[{"type":"function","function":{"name":"capability_check","description":"Return an acknowledgement. No parameters.","parameters":{"type":"object","properties":{},"additionalProperties":false}}}]});
        let named = tool_mode(&url, &mut body) && stream;
        if named {
            body["tool_choice"] = json!({"type":"function","function":{"name":"capability_check"}})
        }
        let send = |body: &Value| {
            crate::chat::complete(url.clone(), key.clone(), body.to_string(), &stop, |_| {})
                .map_err(|e| {
                    let group = if e.starts_with("HTTP")
                        || e.contains("服务返回错误")
                        || e.contains("连接模型")
                    {
                        "接口服务"
                    } else {
                        "响应兼容性"
                    };
                    let detail = if key.is_empty() {
                        e
                    } else {
                        e.replace(&key, "[已隐藏]")
                    };
                    format!("{group} · {}", clip(&redact(&detail), 260))
                })
        };
        let mut test = || -> Result<(), String> {
            let r = send(&body)?;
            if r.calls.is_empty() {
                return Err("工具调用 · 只收到文本，未收到 tool_calls。请检查模型和中转服务是否透传 tools。".into());
            }
            if r.calls.len() != 1
                || r.calls[0].name != "capability_check"
                || serde_json::from_str::<Value>(&r.calls[0].args).ok() != Some(json!({}))
            {
                return Err("响应兼容性 · 调用次数、函数名或参数与检测要求不符".into());
            }
            body.as_object_mut().unwrap().remove("tool_choice");
            let messages = body["messages"].as_array_mut().unwrap();
            messages.push(r.message());
            messages.push(tool_response(&r.calls[0].id, "OK"));
            let done = send(&body).map_err(|e| format!("结果回传 · {e}"))?;
            if done.calls.is_empty() && !done.text.trim().is_empty() {
                Ok(())
            } else {
                Err("结果回传 · 已收到结构化调用，但未收到后续文本".into())
            }
        };
        match test() {
            Ok(()) => return Ok(!stream),
            Err(e) => {
                failures.push(format!(
                    "{} / {} · {e}",
                    if stream { "流式" } else { "非流式" },
                    if named {
                        "指定函数"
                    } else {
                        "自动选择"
                    }
                ));
                if e.contains("HTTP 401") || e.contains("HTTP 403") || e.contains("HTTP 429") {
                    break;
                }
            }
        }
    }
    Err(failures.join("\n"))
}
impl GxboardApp {
    pub(in crate::app) fn reset_provider(&mut self) {
        self.features.assistant.generation += 1;
        self.features.assistant.probe.clear();
        self.state.assistant.verified.clear();
        self.state.assistant.plain = false;
        self.features.db.inline_sql = false;
    }
    pub(in crate::app) fn probe_model(&mut self, cx: &mut Context<Self>) {
        if !self.state.settings.ai_acp.is_empty()
            || !self.state.settings.ai_configured
            || self.features.assistant.checking
            || self.features.assistant.task.is_some()
        {
            return;
        }
        let endpoint = self.endpoint();
        let key_generation = self.features.assistant.generation;
        let url = self.chat_url();
        let key = self.state.settings.ai_api_key.clone();
        let model = self.state.settings.ai_model.clone();
        self.features.assistant.checking = true;
        self.features.assistant.probe = "正在验证工具调用与结果回传…".into();
        self.state.assistant.verified.clear();
        cx.notify();
        let future = cx.background_spawn(async move { probe(url, key, model) });
        cx.spawn(async move |this, cx| {
            let outcome = future.await;
            let _ = this.update(cx, |app, cx| {
                app.features.assistant.checking = false;
                if app.endpoint() != endpoint || key_generation != app.features.assistant.generation
                {
                    app.features.assistant.probe.clear();
                    app.probe_model(cx);
                    cx.notify();
                    return;
                }
                app.features.assistant.probe = match outcome {
                    Ok(plain) => {
                        app.state.assistant.verified = endpoint;
                        app.state.assistant.plain = plain;
                        if plain {
                            "支持工具调用 · 非流式".into()
                        } else {
                            "支持工具调用 · 流式".into()
                        }
                    }
                    Err(e) => {
                        app.state.assistant.plain = false;
                        format!("验证未通过，暂用对话\n{e}")
                    }
                };
                app.persist();
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn open_ai_settings(&mut self, cx: &mut Context<Self>) {
        self.features.home.panel = false;
        self.features.assistant.menu = "";
        self.visit_page(8, cx);
        self.settings_open_section(3, cx)
    }
    pub(in crate::app) fn editing_rules(&self) -> bool {
        self.features.assistant.menu == "rules" && self.features.assistant.scope.is_some()
    }
    pub(in crate::app) fn showing_assistant_options(&self) -> bool {
        self.features.home.panel && self.features.assistant.menu == "settings"
    }
    pub(in crate::app) fn close_assistant_dialog(&mut self) {
        self.features.assistant.menu = "";
        self.features.assistant.scope = None;
    }
    pub(super) fn edit_rules(&mut self, scope: Resource, cx: &mut Context<Self>) {
        let text = std::fs::read_to_string(path(&scope)).unwrap_or_default();
        self.features.forms.instruction_text = text;
        self.features.assistant.scope = Some(scope);
        self.features.assistant.menu = "rules";
        self.features.active_input = Some(InputId::InstructionText);
        cx.notify()
    }
    pub(in crate::app) fn rules_dialog_body(&self) -> crate::app::dialogs::DialogBody {
        let scope = self.features.assistant.scope.clone().unwrap();
        Box::new(move |app, d, _, cx| app.rules_editor(d, &scope, cx))
    }
    fn rules_editor(&self, dialog: Dialog, r: &Resource, cx: &mut Context<Self>) -> Dialog {
        let file = path(r);
        let open = file.clone();
        let title = if r.kind == "global" {
            "全局指令".into()
        } else {
            format!("指令 · {}", r.display())
        };
        dialog
            .title(title)
            .w(px(560.))
            .overlay_closable(false)
            .description("按全局、模块、资源顺序加载。仅填写可发给模型的内容，下一次任务生效。")
            .child(self.input_box(
                InputId::InstructionText,
                "记录偏好或工作约定。指令不能授予操作权限。",
                cx,
            ))
            .footer(
                DialogFooter::new()
                    .child(self.dialog_action(
                        "rule-file",
                        "打开文件",
                        false,
                        cx,
                        move |a, cx| {
                            let result =
                                std::fs::create_dir_all(open.parent().unwrap()).and_then(|_| {
                                    std::fs::OpenOptions::new()
                                        .append(true)
                                        .create(true)
                                        .open(&open)
                                });
                            match result {
                                Ok(_) => cx.open_with_system(&open),
                                Err(e) => a.set_toast(e.to_string(), cx),
                            }
                        },
                    ))
                    .child(div().flex_1())
                    .child(
                        self.dialog_action("rule-close", "取消", false, cx, |a, cx| {
                            a.close_assistant_dialog();
                            cx.notify()
                        }),
                    )
                    .child(
                        self.dialog_action("rule-save", "保存", true, cx, move |a, cx| {
                            let data = &a.features.forms.instruction_text;
                            if data.chars().count() > 2400 {
                                a.set_toast("每层指令最多 2400 个字符", cx);
                                return;
                            }
                            match std::fs::create_dir_all(file.parent().unwrap())
                                .and_then(|_| std::fs::write(&file, data))
                            {
                                Ok(()) => {
                                    a.close_assistant_dialog();
                                    a.set_toast("指令已保存", cx)
                                }
                                Err(e) => a.set_toast(e.to_string(), cx),
                            }
                        }),
                    ),
            )
    }
    fn choose_mode(&mut self, m: Mode, cx: &mut Context<Self>) {
        if self.features.assistant.task.is_some() {
            self.set_toast("请先停止或完成当前任务", cx);
            return;
        }
        self.state.assistant.mode = m;
        self.features.assistant.menu = "";
        self.persist();
        self.set_toast(format!("{} · 将持续生效", m.label()), cx)
    }
    pub(super) fn mode_picker(&self, cx: &mut Context<Self>) -> Div {
        let mut view = div().flex().flex_col().gap(px(4.)).w_full();
        for (i, m) in [Mode::ReadOnly, Mode::Ask, Mode::Auto]
            .into_iter()
            .enumerate()
        {
            let chosen = m == self.state.assistant.mode;
            view = view.child(
                div()
                    .id(format!("permission-{i}"))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(8.))
                    .px(px(10.))
                    .py(px(8.))
                    .cursor_pointer()
                    .when(chosen, |s| s.bg(primary_soft()))
                    .hover(|s| s.bg(picked_color()))
                    .child(kit_icon(
                        if chosen { "circle-check" } else { "circle" },
                        16.,
                        if chosen { accent_color() } else { fg_muted() },
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap(px(3.))
                            .child(m.label())
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(fg_muted())
                                    .child(m.desc()),
                            ),
                    )
                    .on_click(cx.listener(move |a, _, _, cx| a.choose_mode(m, cx))),
            )
        }
        view.child(
            div()
                .px(px(10.))
                .text_size(px(11.))
                .text_color(fg_muted())
                .child("选择后持续生效，敏感内容另行授权。"),
        )
    }
    pub(in crate::app) fn assistant_settings(&self, cx: &mut Context<Self>) -> Div {
        let ai = &self.features.assistant;
        let status = if ai.probe.is_empty() {
            if self.granted() {
                "已验证工具调用"
            } else {
                "尚未验证 · 仅对话"
            }
        } else {
            &ai.probe
        };
        let count = self.state.assistant.grants.len();
        let acp = !self.state.settings.ai_acp.is_empty();
        let mut line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(kit_icon("shield-check", 16., fg_secondary()))
            .child(div().font_weight(WEIGHT_MEDIUM).child("操作权限"))
            .child(div().flex_1());
        if !acp && self.state.settings.ai_configured {
            line = line.child(self.action(
                "probe-tools",
                if ai.checking {
                    "检测中…"
                } else {
                    "检测工具调用"
                },
                false,
                cx,
                |a, cx| a.probe_model(cx),
            ));
        }
        let mut modes = div().flex().flex_wrap().gap_2();
        for (i, m) in [Mode::ReadOnly, Mode::Ask, Mode::Auto]
            .into_iter()
            .enumerate()
        {
            let chosen = m == self.state.assistant.mode;
            modes = modes.child(
                div()
                    .id(("settings-mode", i))
                    .flex_1()
                    .min_w(px(134.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if chosen {
                        primary_ring()
                    } else {
                        border_soft()
                    })
                    .cursor_pointer()
                    .p_2()
                    .when(chosen, |s| s.bg(primary_soft()))
                    .hover(|s| s.bg(picked_color()))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(kit_icon(
                                ["eye", "shield-check", "zap"][i],
                                15.,
                                if chosen { accent_color() } else { fg_muted() },
                            ))
                            .child(m.label())
                            .child(div().flex_1())
                            .when(chosen, |s| s.child(kit_icon("check", 14., accent_color()))),
                    )
                    .child(
                        div()
                            .mt_1()
                            .text_size(px(11.))
                            .text_color(fg_muted())
                            .child(m.desc()),
                    )
                    .on_click(cx.listener(move |a, _, _, cx| a.choose_mode(m, cx))),
            );
        }
        let note = if acp {
            "以下权限适用于 GXboard 内置命令。ACP 代理使用自身的配置，客户端拒绝代理发起的权限申请。"
        } else {
            status
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .pt_3()
            .border_t_1()
            .border_color(border_soft())
            .child(line);
        if acp || self.state.settings.ai_configured {
            let color = if note.starts_with("验证未通过") {
                danger_text()
            } else {
                fg_muted()
            };
            panel = panel.child(
                div()
                    .text_size(px(12.))
                    .text_color(color)
                    .child(note.to_owned()),
            );
        }
        panel
            .child(modes)
            .children(
                self.state
                    .assistant
                    .rules
                    .iter()
                    .enumerate()
                    .map(|(i, (key, title))| {
                        let k = key.clone();
                        div()
                            .flex()
                            .gap(px(8.))
                            .items_center()
                            .child(div().flex_1().text_size(px(12.)).child(title.clone()))
                            .child(self.action(
                                format!("revoke-{i}"),
                                "撤销",
                                false,
                                cx,
                                move |a, cx| {
                                    a.state.assistant.rules.remove(&k);
                                    a.persist();
                                    cx.notify()
                                },
                            ))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(self.action(
                        "reset-consent",
                        format!("撤销长期数据授权（{count}）"),
                        false,
                        cx,
                        |a, cx| {
                            a.state.assistant.grants.clear();
                            a.persist();
                            a.set_toast("已撤销全部数据授权", cx)
                        },
                    ))
                    .child(
                        self.action("global-md", "编辑全局指令", false, cx, |a, cx| {
                            a.edit_rules(global(), cx)
                        }),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(fg_secondary())
                    .child("在各工作区的助手菜单中可编辑模块指令与资源指令。"),
            )
    }
}
